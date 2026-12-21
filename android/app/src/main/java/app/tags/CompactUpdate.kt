package app.tags

import android.content.ContentValues
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.provider.MediaStore
import java.io.DataInputStream
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.security.DigestOutputStream
import java.security.MessageDigest
import java.util.zip.GZIPInputStream

/** Recreate the signed APK using only bundled model files. Never execute patch instructions. */
internal object CompactUpdate {
    fun rebuild(source: InputStream, target: OutputStream, asset: (String) -> InputStream) {
        val input = DataInputStream(GZIPInputStream(source.buffered()))
        require(input.readLong() == 0x5441475341504b31L) // TAGSAPK1
        val expected = ByteArray(32).also(input::readFully)
        val digest = MessageDigest.getInstance("SHA-256")
        val output = DigestOutputStream(target, digest)
        val buffer = ByteArray(128 * 1024)
        var remaining = 1024 * 1024 * 1024
        fun copy(from: InputStream, size: Int) {
            require(size in 0..remaining)
            remaining -= size
            var left = size
            while (left > 0) {
                val n = from.read(buffer, 0, minOf(buffer.size, left))
                require(n > 0)
                output.write(buffer, 0, n)
                left -= n
            }
        }
        val allowed = Regex("(models|meaning)/[a-zA-Z0-9_]+\\.(ort|bin)")
        repeat(128) {
            copy(input, input.readInt())
            val name = input.readUTF()
            if (name.isEmpty()) {
                require(input.read() == -1 && digest.digest().contentEquals(expected))
                return
            }
            require(allowed.matches(name))
            asset(name).use { copy(it, input.readInt()) }
        }
        error("Too many entries")
    }

    @Suppress("DEPRECATION")
    fun prepare(ctx: Context, uri: Uri): String {
        val apk = File.createTempFile("update", ".apk", ctx.cacheDir)
        val resolver = ctx.contentResolver
        try {
            requireNotNull(resolver.openInputStream(uri)).use { source ->
                apk.outputStream().use { rebuild(source, it) { name -> ctx.assets.open(name) } }
            }
            // The checksum inside an untrusted patch cannot authenticate it. Require the
            // installed package's signing certificate and a strictly newer version too.
            val pm = ctx.packageManager
            // Some versions (10 and 13) read an APK file's certificates only for GET_SIGNATURES.
            val flags = PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES
            val current = pm.getPackageInfo(ctx.packageName, flags)
            val next = requireNotNull(pm.getPackageArchiveInfo(apk.path, flags))
            require(next.packageName == ctx.packageName && next.longVersionCode > current.longVersionCode)
            val signers = requireNotNull(current.signingInfo).apkContentsSigners
            require(signers.isNotEmpty() && signers.contentEquals(requireNotNull(next.signingInfo).apkContentsSigners))
            val filename = "Tags-${next.longVersionCode}.apk"
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, filename)
                put(MediaStore.Downloads.MIME_TYPE, "application/vnd.android.package-archive")
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val dest = requireNotNull(resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values))
            try {
                requireNotNull(resolver.openOutputStream(dest)).use { out ->
                    apk.inputStream().use { it.copyTo(out, 128 * 1024) }
                }
                values.clear()
                values.put(MediaStore.Downloads.IS_PENDING, 0)
                check(resolver.update(dest, values, null, null) == 1)
            } catch (e: Exception) {
                resolver.delete(dest, null, null)
                throw e
            }
            return filename
        } finally {
            apk.delete()
        }
    }
}
