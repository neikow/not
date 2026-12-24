package dev.lysen.not

import android.content.Context
import androidx.core.content.edit

/**
 * Where the app was left: the tab, the task list, the notes folder and note, the workout. Kept on
 * this device so reopening the app (even after the system or a swipe closed it) lands back there.
 * Anything since deleted falls back where each screen already falls back to (the Inbox, all notes).
 */
class ScreenMemory(context: Context) {
    private val prefs = context.getSharedPreferences("screen", Context.MODE_PRIVATE)

    var tab: Tab
        get() = prefs.getString(TAB, null)?.let { name -> Tab.entries.firstOrNull { it.name == name } } ?: Tab.Tasks
        set(value) = prefs.edit { putString(TAB, value.name) }

    var list: String? by string(LIST)
    var folder: String? by string(FOLDER)
    var note: String? by string(NOTE)
    var workout: String? by string(WORKOUT)
    /** The workout last opened, kept after leaving it: the rest bubble's way back, even after a restart. */
    var lastWorkout: String? by string(LAST_WORKOUT)
    /** The session where one more exercise was picked after it was done: it isn't offered again. */
    var oneMoreIn: String? by string(ONE_MORE_IN)

    /** What was being typed in quick add: its text, then each word kept as text, a line each. */
    var draft: String? by string(DRAFT)

    /** Tasks whose subtasks are hidden in the lists. */
    var collapsed: Set<String>
        get() = prefs.getStringSet(COLLAPSED, null)?.toSet().orEmpty()
        set(value) = prefs.edit { putStringSet(COLLAPSED, value) }

    /** Sets are typed as shorthand ("24kg x 10") instead of by their numbers. */
    var typesSets: Boolean
        get() = prefs.getBoolean(TYPES_SETS, false)
        set(value) = prefs.edit { putBoolean(TYPES_SETS, value) }

    private fun string(key: String) = object : kotlin.properties.ReadWriteProperty<Any?, String?> {
        override fun getValue(thisRef: Any?, property: kotlin.reflect.KProperty<*>) = prefs.getString(key, null)
        override fun setValue(thisRef: Any?, property: kotlin.reflect.KProperty<*>, value: String?) =
            prefs.edit { if (value == null) remove(key) else putString(key, value) }
    }

    private companion object {
        const val TAB = "tab"
        const val LIST = "list"
        const val FOLDER = "folder"
        const val NOTE = "note"
        const val WORKOUT = "workout"
        const val LAST_WORKOUT = "last_workout"
        const val DRAFT = "draft"
        const val ONE_MORE_IN = "one_more_in"
        const val TYPES_SETS = "types_sets"
        const val COLLAPSED = "collapsed"
    }
}
