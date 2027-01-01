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

/** The emojis, by category, the ones used last first. Takes the place of the keys. */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
class EmojiPanel(
    context: Context,
    private val prefs: Prefs,
    private val onEmoji: (String) -> Unit,
    onLetters: () -> Unit,
    onBackspace: (View, MotionEvent) -> Unit,
) : LinearLayout(context) {
    private val dp = resources.displayMetrics.density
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
        val bar = LinearLayout(context)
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
        grid.numColumns = GridView.AUTO_FIT
        grid.columnWidth = (44 * dp).toInt()
        grid.stretchMode = GridView.STRETCH_COLUMN_WIDTH
        grid.adapter = adapter
        grid.setOnItemClickListener { _, _, i, _ ->
            shown.getOrNull(i)?.let {
                onEmoji(it)
                prefs.recentEmojis = (listOf(it) + prefs.recentEmojis).distinct().take(40)
            }
        }
        addView(grid, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
        val bottom = LinearLayout(context).apply { setPadding((3 * dp).toInt(), 0, (3 * dp).toInt(), (3 * dp).toInt()) }
        bottom.addView(TextView(context).apply {
            text = "ABC"
            gravity = Gravity.CENTER
            textSize = 15f
            setTextColor(context.getColor(R.color.key_text))
            setBackgroundResource(R.drawable.bar_button)
            setOnClickListener { onLetters() }
        }, LayoutParams((72 * dp).toInt(), LayoutParams.MATCH_PARENT))
        bottom.addView(View(context), LayoutParams(0, 1, 1f))
        bottom.addView(ImageView(context).apply {
            setImageResource(R.drawable.ic_key_backspace)
            setColorFilter(context.getColor(R.color.key_text))
            scaleType = ImageView.ScaleType.CENTER
            contentDescription = context.getString(R.string.key_backspace)
            setBackgroundResource(R.drawable.bar_button)
            setOnTouchListener { v, e -> onBackspace(v, e); true }
        }, LayoutParams((72 * dp).toInt(), LayoutParams.MATCH_PARENT))
        addView(bottom, LayoutParams(LayoutParams.MATCH_PARENT, (44 * dp).toInt()))
    }

    /** Opens on the recent ones, or on the faces when there are none yet. */
    fun open() = open(if (prefs.recentEmojis.isEmpty()) 1 else 0)

    private fun open(category: Int) {
        shown = if (category == 0) prefs.recentEmojis else list(category)
        tabs.forEachIndexed { i, t -> t.alpha = if (i == category) 1f else 0.45f }
        adapter.notifyDataSetChanged()
        grid.setSelection(0)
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
