package app.rpvault.remote_password_vault

import android.content.Context
import android.net.wifi.WifiManager
import android.os.Bundle
import android.view.WindowManager.LayoutParams.FLAG_SECURE
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    // Held while Wi-Fi sync listens: without it Android drops the multicast packets mDNS needs.
    private var multicast: WifiManager.MulticastLock? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Screenshots are blocked everywhere except the Images tab; this also hides the app in recent apps.
        window.setFlags(FLAG_SECURE, FLAG_SECURE)
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        // lib/screen_capture.dart: "setSecure" true blocks captures, false allows them (Images tab).
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "rpv/screen").setMethodCallHandler { call, result ->
            if (call.method == "setSecure") {
                if (call.arguments as Boolean) window.addFlags(FLAG_SECURE) else window.clearFlags(FLAG_SECURE)
                result.success(null)
            } else {
                result.notImplemented()
            }
        }
        // lib/sync.dart: "acquire" while Wi-Fi sync runs (from unlock), "release" when it ends.
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "rpv/wifi").setMethodCallHandler { call, result ->
            when (call.method) {
                "acquire" -> {
                    if (multicast == null) {
                        val wifi = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
                        multicast = wifi.createMulticastLock("rpv-wifi-sync").apply {
                            setReferenceCounted(false)
                            acquire()
                        }
                    }
                    result.success(null)
                }
                "release" -> {
                    multicast?.release()
                    multicast = null
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        }
    }
}
