package app.rpvault.remote_password_vault

import android.os.Bundle
import android.view.WindowManager
import io.flutter.embedding.android.FlutterActivity

class MainActivity : FlutterActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Screenshots are always blocked on the Passwords tab; this also hides the app in recent apps.
        // shortcut: whole app for now; per tab once the Images tab (screenshots allowed) arrives in F5.
        window.setFlags(WindowManager.LayoutParams.FLAG_SECURE, WindowManager.LayoutParams.FLAG_SECURE)
    }
}
