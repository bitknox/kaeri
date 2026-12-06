// Hide chat in rooms reaches the engine: on the switch, and once a room is joined with it on, so
// the room stops cueing chat to the seats as Apple's does.

package app.kaeri.store.room

import app.kaeri.engine.model.Event
import app.kaeri.engine.model.RoomCommand
import app.kaeri.engine.model.RoomConnection
import app.kaeri.engine.model.RoomEpisode
import app.kaeri.engine.model.RoomView
import app.kaeri.store.DevicePreferences
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class RoomHideChatTest {
    private val context = RuntimeEnvironment.getApplication()

    private fun view(id: String) = RoomView(
        roomId = id,
        name = "Mika's room",
        episode = RoomEpisode(900001u, "9"),
        position = 12.0,
        positionAtMs = 0,
        connection = RoomConnection.Connected,
        link = "https://kaeri.app/r#v1.$id",
    )

    @Test
    fun theSwitchTellsTheEngine() {
        val sent = mutableListOf<RoomCommand>()
        val room = RoomModel { sent += it }
        room.setHideChat(context, true)
        room.setHideChat(context, false)
        assertEquals(listOf<RoomCommand>(RoomCommand.HideChat(true), RoomCommand.HideChat(false)), sent)
    }

    @Test
    fun aRoomJoinedWithItOnHearsIt() {
        DevicePreferences.of(context).edit().putBoolean("party_hide_chat", true).commit()
        val sent = mutableListOf<RoomCommand>()
        val room = RoomModel { sent += it }
        room.loadHideChat(context)
        room.apply(Event.RoomJoined(view("room-a")))
        assertEquals(listOf<RoomCommand>(RoomCommand.HideChat(true)), sent)
    }

    @Test
    fun aRoomJoinedBeforeTheSwitchWasReadHearsItOnRead() {
        DevicePreferences.of(context).edit().putBoolean("party_hide_chat", true).commit()
        val sent = mutableListOf<RoomCommand>()
        val room = RoomModel { sent += it }
        room.apply(Event.RoomJoined(view("room-a")))
        room.loadHideChat(context)
        assertEquals(listOf<RoomCommand>(RoomCommand.HideChat(true)), sent)
    }

    @Test
    fun withItOffNothingIsSent() {
        DevicePreferences.of(context).edit().putBoolean("party_hide_chat", false).commit()
        val sent = mutableListOf<RoomCommand>()
        val room = RoomModel { sent += it }
        room.loadHideChat(context)
        room.apply(Event.RoomJoined(view("room-a")))
        assertEquals(emptyList<RoomCommand>(), sent)
    }
}
