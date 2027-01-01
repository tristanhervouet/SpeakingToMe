package com.speakingtome.keyboard

import android.app.Activity
import android.os.Bundle
import android.view.View
import android.view.WindowManager
import android.widget.EditText
import android.widget.TextView
import com.speakingtome.core.ClipAction
import com.speakingtome.core.DictationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** Changes the title or the text of an item of WinPaste: a window, as the keyboard cannot type in itself. */
class ClipEditActivity : Activity() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.clip_edit)
        window.setLayout(WindowManager.LayoutParams.MATCH_PARENT, WindowManager.LayoutParams.WRAP_CONTENT)
        val id = intent.getStringExtra(ID) ?: return finish()
        val title = findViewById<EditText>(R.id.edit_title)
        val text = findViewById<EditText>(R.id.edit_text)
        val save = findViewById<View>(R.id.edit_save)
        findViewById<View>(R.id.edit_cancel).setOnClickListener { finish() }
        save.isEnabled = false
        scope.launch {
            val book = Clips.load(this@ClipEditActivity)
            val line = book?.get(id) ?: return@launch finish()
            val before = book.text(id).orEmpty()
            // After a rotation, what was typed is already back.
            if (savedInstanceState == null) {
                title.setText(line.title)
                text.setText(before)
            }
            findViewById<View>(R.id.edit_rich).visibility = if (line.rich) View.VISIBLE else View.GONE
            if (line.image != null) for (v in listOf<View>(text, findViewById(R.id.edit_text_label))) v.visibility = View.GONE
            save.isEnabled = true
            save.setOnClickListener {
                val now = text.text.toString()
                if (now.isBlank() && line.image == null) return@setOnClickListener show(getString(R.string.clips_e_empty))
                save.isEnabled = false
                scope.launch {
                    try {
                        Clips.act(this@ClipEditActivity, id, ClipAction.Edit(title.text.toString(), now.takeIf { it != before }))
                        sending.launch { Clips.sendQuietly(applicationContext, asked = true) }
                        finish()
                    } catch (e: DictationException.Failed) {
                        show(clipsError(this@ClipEditActivity, e.code))
                        save.isEnabled = true
                    } catch (e: java.io.IOException) {
                        show(clipsError(this@ClipEditActivity, "E:" + e.javaClass.simpleName))
                        save.isEnabled = true
                    }
                }
            }
        }
    }

    private fun show(error: String) {
        findViewById<TextView>(R.id.edit_error).apply {
            text = error
            visibility = View.VISIBLE
        }
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        const val ID = "id"
        /** Goes on once the window is closed. */
        private val sending = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    }
}
