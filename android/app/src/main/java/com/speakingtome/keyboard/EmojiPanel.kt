package com.speakingtome.keyboard

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Paint
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.GridView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView

/**
 * The emojis, by category, the ones used last first, and a search. Takes the
 * place of the keys. A long press on a hand or a person gives its skin colours;
 * the one chosen is then used for all.
 */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
class EmojiPanel(
    context: Context,
    private val prefs: Prefs,
    private val onEmoji: (String) -> Unit,
    private val onSearch: (Boolean) -> Unit,
    onGifs: () -> Unit,
    onLetters: () -> Unit,
    onBackspace: (View, MotionEvent) -> Unit,
) : LinearLayout(context), Finder {
    private val dp = resources.displayMetrics.density
    private val bar = LinearLayout(context)
    /** The colours of the emoji held, in place of the categories. */
    private val colours = LinearLayout(context).apply { visibility = GONE }
    private val find = FindField(context, context.getString(R.string.emoji_search), { if (!searching) onSearch(true) }, {
        query = ""
        if (searching) onSearch(false)
    })
    private val letters = TextView(context)
    private val erase = ImageView(context)
    private val gif = TextView(context)
    private var category = 0
    private var search: EmojiSearch? = null

    override val above = 138
    override var query = ""
        set(v) {
            if (field == v) return
            field = v
            update()
        }
    override var searching = false
        set(v) {
            field = v
            for (b in listOf(letters, erase)) b.visibility = if (v) GONE else VISIBLE
            showGifs()
            if (v && search == null) kotlin.concurrent.thread {
                val s = context.assets.open("emoji.txt").bufferedReader().useLines { EmojiSearch(it) }
                post { search = s; update() }
            }
            update()
        }
    /** Whether GIFs can be looked for here. */
    var gifs = false
        set(v) { field = v; showGifs() }

    private fun showGifs() { gif.visibility = if (gifs && !searching) VISIBLE else GONE }
    private val grid = GridView(context)
    private val tabs = mutableListOf<TextView>()
    private var shown = emptyList<String>()
    private val adapter = object : BaseAdapter() {
        override fun getCount() = shown.size
        override fun getItem(i: Int) = shown[i]
        override fun getItemId(i: Int) = i.toLong()
        override fun getView(i: Int, old: View?, parent: ViewGroup): View = ((old as? TextView) ?: TextView(context).apply {
            gravity = Gravity.CENTER
            textSize = 26f
            setTextColor(context.getColor(R.color.key_text))
            layoutParams = ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, (46 * dp).toInt())
        }).apply { text = shown[i] }
    }

    init {
        orientation = VERTICAL
        CATEGORIES.forEachIndexed { i, (icon, _) ->
            tabs += TextView(context).apply {
                text = icon
                gravity = Gravity.CENTER
                textSize = 18f
                setTextColor(context.getColor(R.color.key_text))
                setOnClickListener { open(i) }
            }.also { bar.addView(it, LayoutParams(0, LayoutParams.MATCH_PARENT, 1f)) }
        }
        addView(bar, LayoutParams(LayoutParams.MATCH_PARENT, (40 * dp).toInt()))
        addView(colours, LayoutParams(LayoutParams.MATCH_PARENT, (46 * dp).toInt()))
        grid.numColumns = GridView.AUTO_FIT
        grid.columnWidth = (44 * dp).toInt()
        grid.stretchMode = GridView.STRETCH_COLUMN_WIDTH
        grid.adapter = adapter
        grid.setOnItemClickListener { _, _, i, _ -> shown.getOrNull(i)?.let(::write) }
        grid.setOnItemLongClickListener { _, _, i, _ -> shown.getOrNull(i)?.let(::showColours) ?: false }
        addView(grid, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
        val bottom = LinearLayout(context).apply { setPadding((3 * dp).toInt(), 0, (3 * dp).toInt(), (3 * dp).toInt()) }
        bottom.addView(letters.apply {
            text = "ABC"
            gravity = Gravity.CENTER
            textSize = 15f
            setTextColor(context.getColor(R.color.key_text))
            setBackgroundResource(R.drawable.bar_button)
            setOnClickListener { onLetters() }
        }, LayoutParams((64 * dp).toInt(), LayoutParams.MATCH_PARENT))
        bottom.addView(find, LayoutParams(0, LayoutParams.MATCH_PARENT, 1f).apply { marginStart = (4 * dp).toInt(); marginEnd = (4 * dp).toInt() })
        bottom.addView(gif.apply {
            text = "GIF"
            gravity = Gravity.CENTER
            textSize = 14f
            setTextColor(context.getColor(R.color.key_text))
            setTypeface(typeface, android.graphics.Typeface.BOLD)
            setBackgroundResource(R.drawable.bar_button)
            setOnClickListener { onGifs() }
        }, LayoutParams((56 * dp).toInt(), LayoutParams.MATCH_PARENT).apply { marginEnd = (4 * dp).toInt() })
        bottom.addView(erase.apply {
            setImageResource(R.drawable.ic_key_backspace)
            setColorFilter(context.getColor(R.color.key_text))
            scaleType = ImageView.ScaleType.CENTER
            contentDescription = context.getString(R.string.key_backspace)
            setBackgroundResource(R.drawable.bar_button)
            setOnTouchListener { v, e -> onBackspace(v, e); true }
        }, LayoutParams((64 * dp).toInt(), LayoutParams.MATCH_PARENT))
        addView(bottom, LayoutParams(LayoutParams.MATCH_PARENT, (44 * dp).toInt()))
    }

    private fun write(emoji: String) {
        onEmoji(emoji)
        prefs.recentEmojis = (listOf(emoji) + prefs.recentEmojis).distinct().take(40)
        if (colours.visibility == VISIBLE) hideColours()
    }

    /** Opens on the recent ones, or on the faces when there are none yet. */
    fun open() {
        query = ""
        open(if (prefs.recentEmojis.isEmpty()) 1 else 0)
    }

    private fun open(category: Int) {
        this.category = category
        query = ""
        update()
    }

    private fun update() {
        val s = search
        shown = when {
            query.isNotBlank() -> s?.find(query).orEmpty().filter(paint::hasGlyph).map(::coloured)
            category == 0 -> prefs.recentEmojis
            else -> list(category).map(::coloured)
        }
        find.show(query, searching)
        tabs.forEachIndexed { i, t -> t.alpha = if (i == category && query.isBlank()) 1f else 0.45f }
        hideColours()
        adapter.notifyDataSetChanged()
        grid.setSelection(0)
    }

    // --- Skin colours -------------------------------------------------------------

    /** Whether it comes in several colours on this phone. */
    private val many = HashMap<String, Boolean>()
    private fun hasColours(emoji: String) = many.getOrPut(emoji) { paint.hasGlyph(EmojiSearch.tones(emoji)[3]) }

    private fun coloured(emoji: String): String {
        val tone = prefs.skinTone
        return if (tone.isNotEmpty() && hasColours(emoji)) EmojiSearch.tone(emoji, tone) else emoji
    }

    private fun showColours(emoji: String): Boolean {
        val plain = EmojiSearch.toneOf(emoji).let { if (it.isEmpty()) emoji else emoji.replace(it, "") }
        if (!hasColours(plain)) return false
        colours.removeAllViews()
        for (e in EmojiSearch.tones(plain)) {
            colours.addView(TextView(context).apply {
                text = e
                gravity = Gravity.CENTER
                textSize = 26f
                setTextColor(context.getColor(R.color.key_text))
                setBackgroundResource(R.drawable.bar_button)
                setOnClickListener {
                    prefs.skinTone = EmojiSearch.toneOf(e)
                    write(e)
                    val at = grid.firstVisiblePosition
                    update()
                    grid.setSelection(at)
                }
            }, LayoutParams(0, LayoutParams.MATCH_PARENT, 1f).apply { setMargins((2 * dp).toInt(), (2 * dp).toInt(), (2 * dp).toInt(), (2 * dp).toInt()) })
        }
        colours.visibility = VISIBLE
        bar.visibility = GONE
        return true
    }

    private fun hideColours() {
        colours.visibility = GONE
        bar.visibility = if (searching) GONE else VISIBLE
    }

    private val lists = HashMap<Int, List<String>>()
    private val paint = Paint()

    /** Only what this version of Android can draw. */
    private fun list(category: Int) = lists.getOrPut(category) {
        CATEGORIES[category].second.split(' ', '\n').filter { it.isNotBlank() && paint.hasGlyph(it) }
    }

    companion object {
        private val CATEGORIES = listOf(
            "🕘" to "",
            "😀" to """
                😀 😃 😄 😁 😆 😅 🤣 😂 🙂 🙃 😉 😊 😇 🥰 😍 🤩 😘 😗 😚 😙 🥲 😋 😛 😜 🤪 😝 🤑 🤗 🤭 🫢 🤫 🤔 🫡 🤐 🤨 😐 😑 😶 🫥 😏 😒 🙄 😬 🤥
                😌 😔 😪 🤤 😴 😷 🤒 🤕 🤢 🤮 🤧 🥵 🥶 🥴 😵 🤯 🤠 🥳 🥸 😎 🤓 🧐 😕 🫤 😟 🙁 😮 😯 😲 😳 🥺 🥹 😦 😧 😨 😰 😥 😢 😭 😱 😖 😣 😞
                😓 😩 😫 🥱 😤 😡 😠 🤬 😈 👿 💀 💩 🤡 👹 👺 👻 👽 👾 🤖 😺 😸 😹 😻 😼 😽 🙀 😿 😾 🙈 🙉 🙊""",
            "👋" to """
                👋 🤚 🖐️ ✋ 🖖 👌 🤌 🤏 ✌️ 🤞 🫰 🤟 🤘 🤙 👈 👉 👆 👇 ☝️ 🫵 👍 👎 ✊ 👊 🤛 🤜 👏 🙌 🫶 👐 🤲 🤝 🙏 ✍️ 💅 🤳 💪 🦾 🦵 🦶 👂 👃 🧠 🦷 👀 👁️ 👅 👄
                👶 🧒 👦 👧 🧑 👱 👨 🧔 👩 🧓 👴 👵 🙍 🙎 🙅 🙆 💁 🙋 🙇 🤦 🤷 👮 🕵️ 👷 🤴 👸 🤵 👰 🤰 🤱 👼 🎅 🤶 🦸 🦹 🧙 🧚 🧛 🧜 🧝 🧞 🧟 💆 💇 🚶 🧍 🧎 🏃 💃 🕺 👯 🧖 🧘 👭 👫 👬 💏 💑 👪 🗣️ 👤 👥 👣""",
            "❤️" to """
                ❤️ 🩷 🧡 💛 💚 💙 🩵 💜 🤎 🖤 🩶 🤍 💔 ❤️‍🔥 ❤️‍🩹 ❣️ 💕 💞 💓 💗 💖 💘 💝 💟 💌 💋 💯 💢 💥 💫 💦 💨 💬 💭 💤 ✨ ⭐ 🌟 🔥 🎉 🎊 ✅ ☑️ ✔️ ❌ ❎ ➕ ➖ ➗ ❓ ❔ ❗ ❕ ‼️ ⁉️ ⚠️ 🚫 ⛔ 📛 🔞 ♻️ 🔴 🟠 🟡 🟢 🔵 🟣 🟤 ⚫ ⚪
                ⬆️ ↗️ ➡️ ↘️ ⬇️ ↙️ ⬅️ ↖️ ↩️ ↪️ 🔄 🔙 🔝 ▶️ ⏸️ ⏹️ ⏩ ⏪ 🔀 🔁 🔊 🔇 🔔 🔕 ♾️ ™️ ©️ ®️ 🆗 🆕 🆒 🆓 🆘 0️⃣ 1️⃣ 2️⃣ 3️⃣ 4️⃣ 5️⃣ 6️⃣ 7️⃣ 8️⃣ 9️⃣ 🔟""",
            "🐶" to """
                🐶 🐱 🐭 🐹 🐰 🦊 🐻 🐼 🐻‍❄️ 🐨 🐯 🦁 🐮 🐷 🐽 🐸 🐵 🐒 🐔 🐧 🐦 🐤 🐣 🦆 🦅 🦉 🦇 🐺 🐗 🐴 🦄 🐝 🐛 🦋 🐌 🐞 🐜 🦟 🕷️ 🦂 🐢 🐍 🦎 🐙 🦑 🦐 🦞 🦀 🐡 🐠 🐟 🐬 🐳 🐋 🦈 🐊 🐅 🐆 🦓 🦍 🐘 🦛 🦏 🐪 🦒 🦘 🐃 🐄 🐎 🐖 🐑 🐐 🦌 🐕 🐩 🐈 🐓 🦃 🦚 🦜 🦢 🕊️ 🐇 🦝 🦥 🐁 🐿️ 🦔 🐾
                🌵 🎄 🌲 🌳 🌴 🌱 🌿 ☘️ 🍀 🍃 🍂 🍁 🍄 🐚 🌾 💐 🌷 🌹 🥀 🌺 🌸 🌼 🌻 🌞 🌝 🌛 🌚 🌕 🌙 🌎 🌍 🌏 🪐 ☄️ ⚡ 🌪️ 🌈 ☀️ 🌤️ ⛅ ☁️ 🌧️ ⛈️ 🌩️ ❄️ ☃️ ⛄ 💧 ☔ ☂️ 🌊""",
            "🍔" to """
                🍏 🍎 🍐 🍊 🍋 🍌 🍉 🍇 🍓 🫐 🍈 🍒 🍑 🥭 🍍 🥥 🥝 🍅 🍆 🥑 🥦 🥬 🥒 🌶️ 🌽 🥕 🧄 🧅 🥔 🍠 🥐 🥯 🍞 🥖 🥨 🧀 🥚 🍳 🥞 🧇 🥓 🥩 🍗 🍖 🌭 🍔 🍟 🍕 🥪 🌮 🌯 🥗 🥘 🍝 🍜 🍲 🍛 🍣 🍱 🥟 🦪 🍤 🍙 🍚 🍘 🍥 🍢 🍡 🍧 🍨 🍦 🥧 🧁 🍰 🎂 🍮 🍭 🍬 🍫 🍿 🍩 🍪 🌰 🥜 🍯 🥛 🍼 ☕ 🍵 🧃 🥤 🧋 🍶 🍺 🍻 🥂 🍷 🥃 🍸 🍹 🍾 🧊 🥄 🍴 🍽️""",
            "⚽" to """
                ⚽ 🏀 🏈 ⚾ 🎾 🏐 🏉 🥏 🎱 🏓 🏸 🏒 🏑 🏏 ⛳ 🏹 🎣 🤿 🥊 🥋 🎽 🛹 ⛸️ 🎿 ⛷️ 🏂 🏋️ 🤸 🤺 🏇 🏄 🏊 🚣 🧗 🚴 🚵 🏆 🥇 🥈 🥉 🏅 🎖️ 🎫 🎪 🤹 🎭 🎨 🎬 🎤 🎧 🎼 🎹 🥁 🎷 🎺 🎸 🎻 🎲 ♟️ 🎯 🎳 🎮 🎰 🧩 🎈 🎁 🎀 🪁
                🚗 🚕 🚙 🚌 🏎️ 🚓 🚑 🚒 🚚 🚜 🛵 🏍️ 🛺 🚲 🛴 🚨 🚃 🚄 🚆 🚇 ✈️ 🛫 🛬 🚀 🛸 🚁 ⛵ 🚤 🛳️ 🚢 ⚓ ⛽ 🚧 🚦 🗺️ 🗿 🗽 🗼 🏰 🏟️ 🎡 🎢 🎠 ⛲ ⛱️ 🏖️ 🏝️ 🏜️ 🌋 ⛰️ 🏔️ 🏕️ ⛺ 🏠 🏡 🏢 🏥 🏦 🏨 🏪 🏫 ⛪ 🕌 🛕 ⛩️ 🌅 🌄 🎆 🎇 🌃 🌉""",
            "💡" to """
                ⌚ 📱 💻 ⌨️ 🖥️ 🖨️ 🖱️ 💾 💿 📷 📸 📹 🎥 📞 ☎️ 📺 📻 ⏱️ ⏰ ⌛ ⏳ 📡 🔋 🔌 💡 🔦 🕯️ 💸 💵 💶 💷 💰 💳 💎 ⚖️ 🔧 🔨 🛠️ ⚙️ 🧲 💣 🔪 🛡️ 🚬 🔮 💈 🔭 🔬 💊 💉 🩹 🩺 🧬 🦠 🧹 🧺 🧻 🚽 🚿 🛁 🧼 🔑 🗝️ 🚪 🛋️ 🛏️ 🧸 🛍️ 🛒 ✉️ 📧 📨 📦 📫 📝 📄 📑 📊 📈 📉 📅 📆 🗑️ 📁 📂 📰 📓 📕 📗 📘 📙 📚 📖 🔖 🔗 📎 📐 📏 📌 📍 ✂️ 🖊️ ✏️ 🔍 🔎 🔒 🔓
                👓 🕶️ 👔 👕 👖 🧣 🧤 🧥 🧦 👗 👘 👙 👚 👛 👜 🎒 👞 👟 👠 👡 👢 👑 👒 🎩 🎓 🧢 💄 💍 🏁 🚩 🏴‍☠️ 🏳️‍🌈 🇫🇷 🇰🇭 🇧🇪 🇨🇭 🇨🇦 🇬🇧 🇺🇸 🇩🇪 🇪🇸 🇮🇹 🇵🇹 🇧🇷 🇳🇱 🇵🇱 🇯🇵 🇨🇳 🇻🇳 🇹🇭 🇪🇺""",
        )
    }
}
