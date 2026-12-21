package app.tags

import app.tags.data.provesDeletion
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ScanPruneTest {
    private val mounted = setOf("external_primary")

    @Test fun onlyAFullScanOfAMountedVolumeForgets() {
        assertTrue(provesDeletion(true, "external_primary", mounted))
        // Limited access, an ejected SD card, and an item from before volumes were kept.
        assertFalse(provesDeletion(false, "external_primary", mounted))
        assertFalse(provesDeletion(true, "1a2b-3c4d", mounted))
        assertFalse(provesDeletion(true, "", mounted))
    }
}
