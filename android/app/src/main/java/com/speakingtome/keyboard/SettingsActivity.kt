package com.speakingtome.keyboard

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.provider.Settings
import android.view.View
import android.view.inputmethod.InputMethodManager
import android.widget.AdapterView
import android.widget.Button
import android.widget.EditText
import android.widget.Spinner
import android.widget.Switch
import android.widget.TextView
import com.speakingtome.core.AzureKey
import com.speakingtome.core.DictationException
import com.speakingtome.core.Keys
import com.speakingtome.core.findAzureRegion
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** Setup (microphone, keyboard), API keys and dictation settings, with a field to try. */
class SettingsActivity : Activity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private lateinit var prefs: Prefs

    private lateinit var mistral: EditText
    private lateinit var gemini: EditText
    private lateinit var azure: EditText
    private lateinit var azureRegion: TextView
    /** Region found for the Azure key, and the key it was found for. */
    private var region = ""
    private var regionKey = ""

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
        findViewById<Button>(R.id.ime_pick).setOnClickListener {
            getSystemService(InputMethodManager::class.java).showInputMethodPicker()
        }

        val keys = prefs.keys
        mistral = findViewById<EditText>(R.id.key_mistral).apply { setText(keys.mistral) }
        gemini = findViewById<EditText>(R.id.key_gemini).apply { setText(keys.gemini) }
        azure = findViewById<EditText>(R.id.key_azure).apply { setText(keys.azure.firstOrNull()?.key.orEmpty()) }
        azureRegion = findViewById(R.id.azure_region)
        region = keys.azure.firstOrNull()?.region.orEmpty()
        regionKey = keys.azure.firstOrNull()?.key.orEmpty()
        if (region.isNotEmpty()) azureRegion.text = getString(R.string.azure_region, region)
        findViewById<Button>(R.id.azure_find).setOnClickListener { findRegion() }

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
        val mic = checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED
        findViewById<TextView>(R.id.mic_state).text = if (mic) "✓ " + getString(R.string.mic_ok) else ""
        findViewById<View>(R.id.mic_allow).visibility = if (mic) View.GONE else View.VISIBLE
        val enabled = getSystemService(InputMethodManager::class.java).enabledInputMethodList.any { it.packageName == packageName }
        findViewById<TextView>(R.id.ime_state).text = if (enabled) "✓ " + getString(R.string.ime_ok) else ""
        findViewById<View>(R.id.ime_enable).visibility = if (enabled) View.GONE else View.VISIBLE
    }

    private fun save() {
        val azureKey = azure.text.toString().trim()
        // A new key needs its region found again (button "Find its region").
        if (azureKey != regionKey) region = ""
        prefs.keys = Keys(
            mistral.text.toString().trim(),
            gemini.text.toString().trim(),
            if (azureKey.isNotEmpty() && region.isNotEmpty()) listOf(AzureKey(region, azureKey)) else emptyList(),
        )
        prefs.dictionary = findViewById<EditText>(R.id.dictionary).text.toString()
        prefs.instructions = findViewById<EditText>(R.id.instructions).text.toString()
    }

    /** An Azure key works in one region only: find it, as on Windows. */
    private fun findRegion() {
        val key = azure.text.toString().trim()
        if (key.isEmpty()) return
        azureRegion.text = getString(R.string.azure_searching)
        scope.launch {
            try {
                region = findAzureRegion(key)
                regionKey = key
                azureRegion.text = getString(R.string.azure_region, region)
                save()
            } catch (e: DictationException.Failed) {
                region = ""
                azureRegion.text = when (e.code) {
                    "E:bad_key" -> getString(R.string.e_bad_key)
                    "E:network", "E:timeout" -> getString(R.string.e_network)
                    else -> getString(R.string.e_other)
                }
            }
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
