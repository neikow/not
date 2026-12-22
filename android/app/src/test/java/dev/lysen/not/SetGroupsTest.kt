package dev.lysen.not

import dev.lysen.not.core.SetLine
import org.junit.Assert.assertEquals
import org.junit.Test

class SetGroupsTest {
    private fun sets(weight: Double?, vararg reps: Int, warmup: Boolean = false) =
        SetLine("raw", true, warmup, weight, if (weight == null) "" else "kg", reps.map { it.toUInt() }, null, null, null, "label", false)

    private fun labels(vararg lines: SetLine) = setGroups(lines.toList()).map { it.label }

    @Test fun setsInARowAtOneWeightReadTogether() {
        assertEquals(listOf("26 kg × 10, 10, 8"), labels(sets(26.0, 10, 10), sets(26.0, 8)))
        assertEquals(listOf("24 kg × 10", "26 kg × 8", "24 kg × 12"), labels(sets(24.0, 10), sets(26.0, 8), sets(24.0, 12)))
        assertEquals(listOf("12, 10 reps"), labels(sets(null, 12), sets(null, 10)))
    }

    @Test fun warmUpsStayApartAndNotesAreLeftOut() {
        val note = SetLine("felt strong", false, false, null, "", emptyList(), null, null, null, "felt strong", false)
        val groups = setGroups(listOf(sets(18.0, 10, warmup = true), sets(18.0, 10), note))
        assertEquals(listOf("18 kg × 10" to true, "18 kg × 10" to false), groups.map { it.label to it.warmup })
    }

    @Test fun cardioKeepsItsLabel() {
        val run = SetLine("5km 25min", true, false, null, "km", emptyList(), 5000.0, 1500u, null, "5 km · 25 min", false)
        assertEquals(listOf("5 km · 25 min"), labels(run))
    }
}
