# Comfort score for a room, from its relative-humidity readings (0-100%).
# This is the function the dashboard uses; the score is shown on a 0-100 gauge.

IDEAL = 45.0


def comfort(readings):
    """100 is ideal; every reading away from 45% costs points."""
    penalty = sum((r - IDEAL) ** 2 for r in readings) / len(readings)
    return 100.0 - penalty / 25.0
