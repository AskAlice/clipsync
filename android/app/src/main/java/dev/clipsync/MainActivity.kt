package dev.clipsync

import android.Manifest.permission.POST_NOTIFICATIONS
import android.Manifest.permission.RECEIVE_SMS
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.provider.Settings
import android.text.InputType
import android.view.View
import android.view.WindowInsetsController
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import rikka.shizuku.Shizuku

class MainActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())
    private val store by lazy { Store(this) }
    private lateinit var status: TextView
    private lateinit var input: EditText
    private lateinit var pair: Button
    private lateinit var toggle: Button
    private lateinit var sms: Button
    private lateinit var shizuku: Button
    private lateinit var battery: Button
    private lateinit var unpair: Button

    private val onShizukuAnswer = Shizuku.OnRequestPermissionResultListener { _, _ -> SyncService.start(this) }

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        val pad = (20 * resources.displayMetrics.density).toInt()
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL; setPadding(pad, pad, pad, pad) }
        fun button(label: String, onClick: () -> Unit) =
            Button(this).apply { text = label; isAllCaps = false; setOnClickListener { onClick() }; column.addView(this) }

        status = TextView(this).apply { textSize = 18f; setPadding(0, 0, 0, pad); column.addView(this) }
        input = EditText(this).apply {
            hint = "Paste the pairing string from your computer"
            contentDescription = "Pairing string"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            column.addView(this)
        }
        pair = button("Pair") {
            runCatching { Wire(input.text.toString()) }
                .onSuccess {
                    store.pairing = input.text.toString().trim()
                    store.enabled = true
                    input.text.clear()
                    input.error = null
                    SyncService.start(this)
                }
                .onFailure { input.error = "That isn't a complete clipsync pairing string" }
            render()
        }
        shizuku = button("Send what I copy (allow Shizuku)") {
            when {
                !Shizuku.pingBinder() -> AlertDialog.Builder(this)
                    .setMessage("Start Shizuku or Shizuku+ first, then come back here. Or switch to the FUTO Keyboard modified for clipsync, which doesn't need Shizuku.")
                    .setPositiveButton("OK", null).show()
                else -> Shizuku.requestPermission(1)
            }
        }
        sms = button("Send login codes from texts (allow SMS)") { requestPermissions(wanted(), 1) }
        battery = button("Keep running in the background") { askBattery() }
        toggle = button("") {
            store.enabled = !store.enabled
            if (store.enabled) SyncService.start(this) else stopService(Intent(this, SyncService::class.java))
            render()
        }
        unpair = button("Unpair this phone") {
            AlertDialog.Builder(this).setMessage("Remove the pairing from this phone?")
                .setPositiveButton("Unpair") { _, _ ->
                    stopService(Intent(this, SyncService::class.java))
                    store.pairing = null
                    render()
                }
                .setNegativeButton("Cancel", null).show()
        }
        val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        if (Build.VERSION.SDK_INT >= 30 && !night) window.decorView.post {
            val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
            window.insetsController?.setSystemBarsAppearance(light, light)
        }
        setContentView(ScrollView(this).apply { fitsSystemWindows = true; addView(column) })
        Shizuku.addRequestPermissionResultListener(onShizukuAnswer)
    }

    override fun onDestroy() {
        Shizuku.removeRequestPermissionResultListener(onShizukuAnswer)
        super.onDestroy()
    }

    override fun onResume() {
        super.onResume()
        SyncService.start(this)
        tick()
    }

    override fun onPause() { main.removeCallbacksAndMessages(null); super.onPause() }

    private fun tick() { render(); main.postDelayed(::tick, 1000) }

    private fun wanted() =
        if (Build.VERSION.SDK_INT >= 33) arrayOf(RECEIVE_SMS, POST_NOTIFICATIONS) else arrayOf(RECEIVE_SMS)

    @SuppressLint("BatteryLife") // sideloaded app; Play's policy on this doesn't apply
    private fun askBattery() = startActivity(
        Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))

    private fun render() {
        val paired = store.pairing != null
        val smsOk = checkSelfPermission(RECEIVE_SMS) == PackageManager.PERMISSION_GRANTED
        fun View.show(on: Boolean) { visibility = if (on) View.VISIBLE else View.GONE }
        input.show(!paired)
        pair.show(!paired)
        shizuku.show(paired && !SyncService.shizukuReady() && !SyncService.keyboardActive(this))
        sms.show(paired && !smsOk)
        battery.show(paired && !getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName))
        toggle.show(paired)
        unpair.show(paired)
        toggle.text = if (store.enabled) "Pause syncing" else "Resume syncing"
        fun mark(on: Boolean) = if (on) "✓" else "✗"
        status.text = when {
            !paired -> "On your computer, run “clipsync show” and scan the code with your camera. Copy the text it finds and paste it here."
            !store.enabled -> "Paused"
            else -> "${SyncService.server}\n\n✓ Computer to phone\n${mark(SyncService.copying(this))} Phone to computer\n${mark(smsOk)} Login codes from texts"
        }
    }
}
