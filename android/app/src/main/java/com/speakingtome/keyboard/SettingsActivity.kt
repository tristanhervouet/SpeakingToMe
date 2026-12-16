package com.speakingtome.keyboard

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.inputmethod.InputMethodManager
import android.widget.AdapterView
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.Spinner
import android.widget.Switch
import android.widget.TextView
import androidx.core.widget.doAfterTextChanged
import com.speakingtome.core.AzureKey
import com.speakingtome.core.DictationException
import com.speakingtome.core.Keys
import com.speakingtome.core.findAzureRegion
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** Outlives the settings screen, for a key still being checked when it closes. */
private val appScope = MainScope()

/** Setup (microphone, keyboard), API keys and dictation settings, with a field to try. */
class SettingsActivity : Activity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private lateinit var prefs: Prefs

    private lateinit var mistral: EditText
    private lateinit var gemini: EditText
    private lateinit var azure: EditText
    private lateinit var azureStatus: TextView
    private lateinit var azureList: LinearLayout
    /** Azure Speech keys, one per region, as on Windows. */
    private var azureKeys = listOf<AzureKey>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.settings)
        prefs = Prefs(this)

        findViewById<Button>(R.id.mic_allow).setOnClickListener {
            requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1)
        }
        findViewById<Button>(R.id.ime_enable).setOnClickListener {
            startActivity(Intent(Settings.ACTION_INPUT_METHOD_SETTINGS))
        }
        // A dictation in the field to try: show its timings at once.
        findViewById<EditText>(R.id.try_field).doAfterTextChanged {
            findViewById<TextView>(R.id.last_timing).text = timingText(prefs.lastTiming)
        }
        findViewById<Button>(R.id.bubble_enable).setOnClickListener {
            startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
        }
        findViewById<Button>(R.id.app_info).setOnClickListener {
            startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.parse("package:$packageName")))
        }
        findViewById<Button>(R.id.ime_pick).setOnClickListener {
            getSystemService(InputMethodManager::class.java).showInputMethodPicker()
        }

        val keys = prefs.keys
        mistral = findViewById<EditText>(R.id.key_mistral).apply { setText(keys.mistral) }
        gemini = findViewById<EditText>(R.id.key_gemini).apply { setText(keys.gemini) }
        azure = findViewById(R.id.key_azure)
        azureStatus = findViewById(R.id.azure_status)
        azureList = findViewById(R.id.azure_list)
        azureKeys = keys.azure
        showAzureKeys()
        findViewById<Button>(R.id.azure_add).setOnClickListener { addAzureKey() }
        azure.setOnEditorActionListener { _, _, _ -> addAzureKey(); true }

        spinner(R.id.language, Prefs.LANGUAGES, prefs.language) { prefs.language = it }
        spinner(R.id.style, Prefs.STYLES, prefs.style) { prefs.style = it }
        spinner(R.id.level, Prefs.LEVELS, prefs.level) { prefs.level = it }
        switch(R.id.voice_commands, prefs.voiceCommands) { prefs.voiceCommands = it }
        switch(R.id.use_field, prefs.useFieldText) { prefs.useFieldText = it }
        switch(R.id.auto_return, prefs.autoReturn) { prefs.autoReturn = it }
        findViewById<EditText>(R.id.dictionary).setText(prefs.dictionary)
        findViewById<EditText>(R.id.instructions).setText(prefs.instructions)
    }

    override fun onResume() {
        super.onResume()
        refreshSetup()
    }

    override fun onPause() {
        save()
        // A key pasted without "Add": add it anyway, even once the screen is left.
        val pending = azure.text.toString().trim()
        if (pending.isNotEmpty() && azureKeys.none { it.key == pending }) {
            val prefs = prefs
            appScope.launch {
                runCatching { findAzureRegion(pending) }.onSuccess { region ->
                    val k = prefs.keys
                    prefs.keys = Keys(k.mistral, k.gemini, k.azure.filter { it.region != region } + AzureKey(region, pending))
                }
            }
        }
        super.onPause()
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        refreshSetup()
    }

    private fun refreshSetup() {
        findViewById<TextView>(R.id.last_timing).text = timingText(prefs.lastTiming)
        val mic = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
        findViewById<TextView>(R.id.mic_state).text = if (mic) "✓ " + getString(R.string.mic_ok) else ""
        findViewById<View>(R.id.mic_allow).visibility = if (mic) View.GONE else View.VISIBLE
        val enabled = getSystemService(InputMethodManager::class.java).enabledInputMethodList.any { it.packageName == packageName }
        findViewById<TextView>(R.id.ime_state).text = if (enabled) "✓ " + getString(R.string.ime_ok) else ""
        findViewById<View>(R.id.ime_enable).visibility = if (enabled) View.GONE else View.VISIBLE
        val bubble = BubbleService.isEnabled(this)
        findViewById<TextView>(R.id.bubble_state).text = if (bubble) "✓ " + getString(R.string.bubble_on) else ""
        findViewById<View>(R.id.bubble_setup).visibility = if (bubble) View.GONE else View.VISIBLE
    }

    private fun save() {
        prefs.keys = Keys(mistral.text.toString().trim(), gemini.text.toString().trim(), azureKeys)
        prefs.dictionary = findViewById<EditText>(R.id.dictionary).text.toString()
        prefs.instructions = findViewById<EditText>(R.id.instructions).text.toString()
    }

    /** An Azure key works in one region only: find it, as on Windows, then keep one key per region. */
    private fun addAzureKey() {
        val key = azure.text.toString().trim()
        if (key.isEmpty()) return
        azureStatus.setTextColor(getColor(R.color.muted))
        azureStatus.text = getString(R.string.azure_searching)
        scope.launch {
            try {
                val region = findAzureRegion(key)
                azureKeys = azureKeys.filter { it.region != region } + AzureKey(region, key)
                azure.setText("")
                azureStatus.text = getString(R.string.azure_added, region)
                showAzureKeys()
                save()
            } catch (e: DictationException.Failed) {
                azureStatus.setTextColor(getColor(R.color.error))
                azureStatus.text = when (e.code) {
                    "E:bad_key" -> getString(R.string.e_bad_key)
                    "E:network", "E:timeout" -> getString(R.string.e_network)
                    else -> getString(R.string.e_other) + " (${e.code})"
                }
            }
        }
    }

    private fun showAzureKeys() {
        azureList.removeAllViews()
        for (k in azureKeys) {
            val row = LinearLayout(this).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
            row.addView(TextView(this).apply {
                text = getString(R.string.azure_region, k.region) + "   ••••" + k.key.takeLast(4)
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            row.addView(Button(this).apply {
                text = getString(R.string.azure_remove)
                setOnClickListener {
                    azureKeys = azureKeys.filter { it.region != k.region }
                    showAzureKeys()
                    save()
                }
            })
            azureList.addView(row)
        }
    }

    private fun spinner(id: Int, values: List<String>, current: String, set: (String) -> Unit) {
        findViewById<Spinner>(id).apply {
            setSelection(values.indexOf(current).coerceAtLeast(0))
            onItemSelectedListener = object : AdapterView.OnItemSelectedListener {
                override fun onItemSelected(parent: AdapterView<*>?, view: View?, position: Int, rowId: Long) = set(values[position])
                override fun onNothingSelected(parent: AdapterView<*>?) {}
            }
        }
    }

    @Suppress("UseSwitchCompatOrMaterialCode")
    private fun switch(id: Int, current: Boolean, set: (Boolean) -> Unit) {
        findViewById<Switch>(id).apply {
            isChecked = current
            setOnCheckedChangeListener { _, checked -> set(checked) }
        }
    }
}
