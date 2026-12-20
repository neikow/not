package dev.lysen.not

/**
 * The icons a pinned workout can wear. The core keeps the [id] (synced, so another device shows
 * the same one); an id this version doesn't know shows as the first.
 */
enum class PinIcon(val id: String, val drawable: Int, val label: String) {
    Strength("strength", R.drawable.ic_fitness, "Weights"),
    Run("run", R.drawable.ic_pin_run, "Run"),
    Bike("bike", R.drawable.ic_pin_bike, "Bike"),
    Yoga("yoga", R.drawable.ic_pin_yoga, "Yoga"),
    Heart("heart", R.drawable.ic_favorite, "Cardio"),
    Flame("flame", R.drawable.ic_flame, "Intense"),
    Timer("timer", R.drawable.ic_timer, "Timed"),
    ;

    companion object {
        fun of(id: String): PinIcon = entries.firstOrNull { it.id == id } ?: Strength
    }
}
