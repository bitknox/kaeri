// Your name in rooms: one name for every room on this device, or none, when the others see the
// kind of device. The engine cleans, saves and sends it; the screens read it from here.

package app.kaeri.store.room

import app.kaeri.engine.model.RoomNameView

/**
 * The name as Settings, the editor and the invite screen read it: [chosen] is the cleaned name
 * set on this device, `null` while none is; [device] is the word the others see then ("Android
 * phone"), in this app's language; [max] is how many characters a name takes.
 */
data class RoomName(val chosen: String?, val device: String, val max: Int = ROOM_NAME_MAX) {
    /** What the others see now: the name, or the kind of device. */
    val shown: String get() = chosen ?: device

    companion object {
        fun of(view: RoomNameView) = RoomName(view.chosen?.takeIf { it.isNotEmpty() }, view.device, view.max.toInt())
    }
}

/** A name takes 24 characters, as the engine clamps it. */
const val ROOM_NAME_MAX = 24

/** The engine's own rules for names, so the field and the faces never differ from what is sent. */
object RoomNames {
    /** The field's text cleaned as people type or paste: the engine's cut at 24, its spaces and characters. */
    fun clean(text: String): String = app.kaeri.engine.ffi.roomNameClean(text)

    /** A face's letter: the name's first character, upper-cased where the script has case. */
    fun initial(name: String): String = app.kaeri.engine.ffi.roomNameInitial(name)

    /** How many characters [text] counts as against the 24. */
    fun count(text: String): Int {
        val it = java.text.BreakIterator.getCharacterInstance()
        it.setText(text)
        var n = 0
        while (it.next() != java.text.BreakIterator.DONE) n++
        return n
    }
}

/**
 * The one local chat line "Others in the room see you as Android phone." with Set a name under
 * it: it sits under the room's first line (the line with id [after]; first while the room has
 * said nothing) and scrolls away with the chat, and [shows] says whether it is still there. It
 * goes, fading, once a name is set, and doesn't come back in that room.
 */
data class SeenAsLine(val roomId: String, val after: ULong?, val shows: Boolean = true)
