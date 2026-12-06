package com.siansiansu.taigikeyboard.engine

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Hakfa fork: tests for release notes base-version matching and upgrade banner state. */
class ReleaseNotesTest {
    @Test
    fun baseVersionStripsBuildMetadata() {
        assertEquals("0.0.7", ReleaseNotesStore.baseVersion("0.0.7+dev-20261130-1800"))
        assertEquals("0.0.6", ReleaseNotesStore.baseVersion("0.0.6"))
    }

    @Test
    fun freshInstallRecordsSilentlyWithoutShowingBanner() {
        var written: String? = null
        val shouldShow = ReleaseNotesBannerState.shouldShowBanner(
            installedVersion = "0.0.7+dev-20261130",
            lastSeenVersion = null,
            writeVersion = { written = it },
        )
        assertFalse(shouldShow)
        assertEquals("0.0.7", written)
    }

    @Test
    fun upgradeFromOlderVersionShowsBanner() {
        var written: String? = null
        val shouldShow = ReleaseNotesBannerState.shouldShowBanner(
            installedVersion = "0.0.7+dev-20261130",
            lastSeenVersion = "0.0.6",
            writeVersion = { written = it },
        )
        assertTrue(shouldShow)
        assertEquals(null, written)
    }

    @Test
    fun sameVersionDoesNotShowBanner() {
        val shouldShow = ReleaseNotesBannerState.shouldShowBanner(
            installedVersion = "0.0.7+dev-20261130",
            lastSeenVersion = "0.0.7",
            writeVersion = {},
        )
        assertFalse(shouldShow)
    }
}
