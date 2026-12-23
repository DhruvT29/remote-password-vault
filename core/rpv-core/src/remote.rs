//! Where sync files live: a private GitHub repository, or any folder all devices can reach.

use std::path::PathBuf;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::{Error, Result};

pub(crate) trait Remote {
    /// (path, handle to fetch it) for every file under devices/.
    fn list(&self) -> Result<Vec<(String, String)>>;
    fn get(&self, handle: &str) -> Result<Vec<u8>>;
    fn put(&self, path: &str, data: &[u8]) -> Result<()>;
}

pub(crate) struct Folder(pub PathBuf);

impl Remote for Folder {
    fn list(&self) -> Result<Vec<(String, String)>> {
        let mut out = Vec::new();
        let Ok(devices) = std::fs::read_dir(self.0.join("devices")) else { return Ok(out) };
        for dev in devices.flatten() {
            for f in std::fs::read_dir(dev.path())?.flatten() {
                let path = format!("devices/{}/{}", dev.file_name().to_string_lossy(), f.file_name().to_string_lossy());
                out.push((path, f.path().to_string_lossy().into_owned()));
            }
        }
        Ok(out)
    }

    fn get(&self, handle: &str) -> Result<Vec<u8>> {
        Ok(std::fs::read(handle)?)
    }

    fn put(&self, path: &str, data: &[u8]) -> Result<()> {
        let p = self.0.join(path);
        std::fs::create_dir_all(p.parent().expect("path has a folder"))?;
        crate::vault::write_atomic(&p, data)
    }
}

/// GitHub's REST API. Files are added with the contents API; listing reads the repository tree.
/// shortcut: one file per upload, so an upload over about 50 MB (several large images at once) would be refused; split uploads if that ever matters.
pub(crate) struct GitHub {
    repo: String,
    token: Zeroizing<String>,
    agent: ureq::Agent,
}

impl GitHub {
    pub fn new(repo: &str, token: &str) -> Self {
        // Short limits bound how long the upload-on-lock thread keeps its copy of the keys on a bad network.
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .build()
            .new_agent();
        GitHub { repo: repo.into(), token: Zeroizing::new(token.into()), agent }
    }

    /// Calls the API; returns (status, JSON body).
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<(u16, Value)> {
        let url = format!("https://api.github.com/repos/{}{path}", self.repo);
        let auth = Zeroizing::new(format!("Bearer {}", self.token.as_str()));
        let net = |e: ureq::Error| Error::Network(format!("GitHub: {e}"));
        let mut resp = match (method, body) {
            ("PUT", Some(b)) => self
                .agent
                .put(&url)
                .header("Authorization", auth.as_str())
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .header("User-Agent", "remote-password-vault")
                .send_json(b)
                .map_err(net)?,
            _ => self
                .agent
                .get(&url)
                .header("Authorization", auth.as_str())
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .header("User-Agent", "remote-password-vault")
                .call()
                .map_err(net)?,
        };
        let status = resp.status().as_u16();
        let text = resp.body_mut().with_config().limit(200 * 1024 * 1024).read_to_string().map_err(net)?;
        let value = serde_json::from_str(&text).unwrap_or(Value::Null);
        match status {
            401 | 403 => Err(Error::Network("GitHub refused the token (check it hasn't expired and can read and write this repository)".into())),
            404 if path.is_empty() => Err(Error::Network(format!("GitHub can't find the repository {} with this token", self.repo))),
            _ => Ok((status, value)),
        }
    }
}

impl Remote for GitHub {
    fn list(&self) -> Result<Vec<(String, String)>> {
        let (_, repo) = self.call("GET", "", None)?;
        let branch = repo["default_branch"].as_str().unwrap_or("main").to_string();
        let (status, tree) = self.call("GET", &format!("/git/trees/{branch}?recursive=1"), None)?;
        if status == 404 || status == 409 {
            return Ok(Vec::new()); // empty repository: nothing synced yet
        }
        if status != 200 {
            return Err(Error::Network(format!("GitHub answered {status} when listing sync files")));
        }
        Ok(tree["tree"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter(|i| i["type"] == "blob")
                    .filter_map(|i| Some((i["path"].as_str()?.to_string(), i["sha"].as_str()?.to_string())))
                    .filter(|(p, _)| p.starts_with("devices/"))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn get(&self, sha: &str) -> Result<Vec<u8>> {
        let (status, blob) = self.call("GET", &format!("/git/blobs/{sha}"), None)?;
        if status != 200 {
            return Err(Error::Network(format!("GitHub answered {status} when downloading a sync file")));
        }
        let content: String = blob["content"].as_str().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
        STANDARD.decode(content).map_err(|_| Error::Corrupt("GitHub sent a sync file that isn't base64".into()))
    }

    fn put(&self, path: &str, data: &[u8]) -> Result<()> {
        if !path.starts_with("devices/") {
            return Err(Error::Invalid("sync files only go under devices/".into()));
        }
        let body = json!({
            "message": "sync",
            "content": STANDARD.encode(data),
            // Generic identity: the repository history shows nothing about who or what synced.
            "committer": { "name": "vault", "email": "vault@example.invalid" },
            "author": { "name": "vault", "email": "vault@example.invalid" },
        });
        for attempt in 0..2 {
            let (status, reply) = self.call("PUT", &format!("/contents/{path}"), Some(body.clone()))?;
            match status {
                200 | 201 => return Ok(()),
                409 if attempt == 0 => std::thread::sleep(Duration::from_secs(2)), // another device committed at the same moment
                s => {
                    let why = reply["message"].as_str().unwrap_or("no reason given");
                    return Err(Error::Network(format!("GitHub answered {s} when uploading a sync file: {why}")));
                }
            }
        }
        Err(Error::Network("GitHub kept refusing the upload; try again".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Read-only check against a real repository: authentication, the tree listing and blob download.
    /// Run with: RPV_GITHUB_REPO=owner/name RPV_GITHUB_TOKEN=... cargo test -- --ignored github
    #[test]
    #[ignore = "talks to GitHub; needs RPV_GITHUB_REPO and RPV_GITHUB_TOKEN"]
    fn github_reads_a_real_repository() {
        let (Ok(repo), Ok(token)) = (std::env::var("RPV_GITHUB_REPO"), std::env::var("RPV_GITHUB_TOKEN")) else { return };
        let g = GitHub::new(&repo, &token);
        let (_, info) = g.call("GET", "", None).unwrap();
        let branch = info["default_branch"].as_str().unwrap().to_string();
        let (status, tree) = g.call("GET", &format!("/git/trees/{branch}?recursive=1"), None).unwrap();
        assert_eq!(status, 200);
        let readme = tree["tree"].as_array().unwrap().iter().find(|i| i["path"] == "README.md").unwrap()["sha"].as_str().unwrap().to_string();
        assert!(String::from_utf8(g.get(&readme).unwrap()).unwrap().starts_with("# Remote Password Vault"));
        assert!(g.list().unwrap().iter().all(|(p, _)| p.starts_with("devices/")));
        assert!(GitHub::new(&repo, "not-a-token").list().is_err());
    }
}