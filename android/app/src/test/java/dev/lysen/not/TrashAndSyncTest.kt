package dev.lysen.not

import dev.lysen.not.core.TrashItem
import dev.lysen.not.core.TrashKind
import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.LocalDateTime
import java.time.ZoneId

class TrashAndSyncTest {
    private val zone = ZoneId.of("Europe/Paris")

    private fun item(title: String, at: String) =
        TrashItem(title, TrashKind.TASK, title, LocalDateTime.parse(at).atZone(zone).toInstant().toEpochMilli(), 0u)

    @Test fun trashIsGroupedByTheDayThingsWereDeleted() {
        val items = listOf(item("a", "2026-11-08T09:00"), item("b", "2026-11-08T00:01"), item("c", "2026-11-07T23:59"), item("d", "2026-10-20T12:00"))
        val days = trashByDay(items, java.time.LocalDate.parse("2026-11-08"), zone).map { (day, group) -> day to group.map { it.title } }
        assertEquals(listOf("Today" to listOf("a", "b"), "Yesterday" to listOf("c"), "Earlier" to listOf("d")), days)
    }

    @Test fun aPairingCodesTimeCountsDownToZero() {
        assertEquals("9:58", countdown(598_900))
        assertEquals("0:05", countdown(5_000))
        assertEquals("0:00", countdown(-3_000))
    }
}
