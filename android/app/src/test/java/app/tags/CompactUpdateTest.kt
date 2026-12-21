package app.tags

import java.io.ByteArrayOutputStream
import java.io.DataOutputStream
import java.io.File
import java.io.OutputStream
import java.security.MessageDigest
import java.util.zip.GZIPOutputStream
import java.util.zip.ZipFile
import org.junit.Assert.*
import org.junit.Test

class CompactUpdateTest {
    private fun patch(name: String = "models/test.ort"): ByteArray {
        val bytes = ByteArrayOutputStream()
        DataOutputStream(GZIPOutputStream(bytes)).use {
            it.writeBytes("TAGSAPK1")
            it.write(MessageDigest.getInstance("SHA-256").digest("beforemodelafter".toByteArray()))
            it.writeInt(6)
            it.writeBytes("before")
            it.writeUTF(name)
            it.writeInt(5)
            it.writeInt(5)
            it.writeBytes("after")
            it.writeUTF("")
        }
        return bytes.toByteArray()
    }

    @Test fun rebuildAndRejectInvalidData() {
        fun build(bytes: ByteArray, model: String = "model"): String {
            val output = ByteArrayOutputStream()
            CompactUpdate.rebuild(bytes.inputStream(), output) { model.byteInputStream() }
            return output.toString("UTF-8")
        }
        assertEquals("beforemodelafter", build(patch()))
        assertThrows(IllegalArgumentException::class.java) { build(patch(), "other") }
        assertThrows(IllegalArgumentException::class.java) { build(patch("../test.ort")) }
        assertThrows(java.io.IOException::class.java) { build(patch().copyOf(24)) }
    }

    // Optional integration fixture. Pass a directory with compact updates and a
    // base/ subdirectory containing the corresponding previous signed APKs.
    @Test fun signedPackages() {
        val dir = System.getenv("TAGS_PATCH_FIXTURES") ?: return
        for (stem in listOf("Tags-android-arm64", "Tags-android-arm64-lite")) {
            ZipFile(File(dir, "base/$stem.apk")).use { apk ->
                File(dir, "$stem.tagsupdate").inputStream().use { input ->
                    CompactUpdate.rebuild(input, OutputStream.nullOutputStream()) { name ->
                        apk.getInputStream(apk.getEntry("assets/$name"))
                    }
                }
            }
        }
    }
}
