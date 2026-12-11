// The fixtures' room, for the room board's shots and recordings (the `room` extra): the testing
// engine's fake room, with Mika and Ren played by the engine, staged to one of its scenes. No
// relay is public: the fake room never leaves the device.

package app.kaeri.store

import android.util.Log
import app.kaeri.engine.ffi.FfiException
import app.kaeri.engine.ffi.FfiFakeRoom
import app.kaeri.engine.ffi.FfiRoomScene
import app.kaeri.engine.model.Command
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

object FixtureRoom {
    /** The fake room's episode: Stardust Wayfarer, episode 9. */
    private const val ID = 900001u
    private const val EPISODE = "9"

    /** The fake room, held for the run: it stops when let go. */
    private var held: FfiFakeRoom? = null

    private fun log(text: String) = Log.i("kaeri", "KAERI_ROOM $text")

    /** Settles the fake members' rooms on the clock while a recording runs (`roomupnext=end`). */
    private val ticker = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** The scene [name] names, as `before-play`, `beforeplay` or `BEFORE_PLAY`. */
    fun named(name: String?): FfiRoomScene? {
        val wanted = name?.filter { it.isLetterOrDigit() }?.lowercase() ?: return null
        return FfiRoomScene.entries.firstOrNull { it.name.filter { c -> c.isLetterOrDigit() }.lowercase() == wanted }
    }

    /** An invite's Join screen, before joining. */
    private fun invited(scene: FfiRoomScene) = scene == FfiRoomScene.INVITED || scene == FfiRoomScene.INVITED_FULL

    /** Scenes with the player open on the room's episode: all but the invites and a room nobody reaches. */
    private fun playing(scene: FfiRoomScene) = !invited(scene) && scene != FfiRoomScene.UNREACHABLE

    /** Scenes where this device's play fails on purpose (an unaired episode), so no picture comes. */
    private fun pictureless(scene: FfiRoomScene) = scene == FfiRoomScene.YOU_NO_SOURCE || scene == FfiRoomScene.YOU_CHOOSING

    /**
     * Your name in rooms, for the room-name board's shots: [unnamed] joins as a device with no name
     * set (it goes by its kind, and the room shows the local "see you as" line); [inviteBy] is who
     * an invite says made it, empty for an invite with no name ("You're invited"); [rename] has a
     * member change their name once the scene is up, as `Mac:Sora`.
     */
    data class Names(val unnamed: Boolean = false, val inviteBy: String = "Mika", val rename: Pair<String, String>? = null) {
        companion object {
            /** From the extras `roomunnamed=1`, `roomby=none|<name>` and `roomrename=<old>:<new>`. */
            fun of(unnamed: String?, by: String?, rename: String?) = Names(
                unnamed = unnamed == "1",
                inviteBy = when (by) {
                    null -> "Mika"
                    "none" -> ""
                    else -> by
                },
                rename = rename?.split(':', limit = 2)?.takeIf { it.size == 2 }?.let { (old, new) -> old to new },
            )
        }
    }

    /**
     * Bring the room to [scene]; true once it is there. [presented] says whether the player is up
     * with a picture. The engine's stage blocks for a few seconds, so it runs off the main thread.
     */
    suspend fun stage(
        scene: FfiRoomScene,
        store: AppStore,
        presented: () -> Boolean,
        after: Long? = null,
        names: Names = Names(),
        upNextAtTheEnd: Boolean = false,
    ): Boolean {
        val engine = withTimeoutOrNull(60_000) {
            while (store.engine == null) delay(50)
            store.engine
        } ?: return false
        // For the morph's recording: the player alone first, then the room joins [after] ms on.
        if (after != null) {
            store.send(Command.Play(ID, EPISODE))
            if (!waited(60, presented)) return false.also { log("roomat: no picture") }
            log("playing, the room in $after ms")
            delay(after)
        }
        val staged = withContext(Dispatchers.IO) {
            try {
                val fake = engine.startFakeRoom().also { held = it }
                if (names.unnamed) fake.unnamed(true)
                fake.stage(scene) && (!invited(scene) || store.followRoomLink(fake.invite(names.inviteBy)))
            } catch (e: FfiException) {
                Log.w("kaeri", "the fake room did not start: ${e.message}")
                false
            }
        }
        if (!staged) return false.also { log("scene ${scene.name} did not stage") }
        if (invited(scene)) {
            if (!waited(10) { store.room.invited.value?.glimpse != null }) log("scene ${scene.name}: no glimpse")
        }
        if (playing(scene)) {
            // The room's episode in the player, unless the room already opened it.
            if (!waited(5) { presented() }) {
                val episode = store.room.view.value?.episode
                if (episode != null) {
                    log("the room opened no player: playing ${episode.episode} here")
                    store.send(Command.Play(episode.id, episode.episode))
                }
            }
            if (pictureless(scene)) {
                // The play fails on its own; give it the time to say so.
                delay(6_000)
            } else if (!waited(60, presented)) {
                return false.also { log("scene ${scene.name}: no picture") }
            }
        }
        // `roomupnext=end`: Mika and Ren already at their Up next point, so the player plays the
        // clip to its end, the room counts for everyone and moves on to episode 10 (the F119
        // recording). The fake settles on the clock as it runs.
        if (upNextAtTheEnd) {
            withContext(Dispatchers.IO) {
                held?.memberReachesUpNext("Mika")
                held?.memberReachesUpNext("Ren")
            }
            ticker.launch {
                while (isActive) {
                    held?.tick() ?: break
                    delay(250)
                }
            }
            log("Mika and Ren at Up next")
        }
        names.rename?.let { (old, new) ->
            withContext(Dispatchers.IO) { held?.memberRenames(old, new) }
            log("$old is now $new")
            // The chat line and the crossfades on the faces and rows, done.
            delay(2_000)
        }
        delay(1_000)
        log("ready ${scene.name.lowercase()}")
        return true
    }

    private suspend fun waited(seconds: Int, condition: () -> Boolean): Boolean =
        withTimeoutOrNull(seconds * 1_000L) {
            while (!condition()) delay(50)
            true
        } ?: false
}
