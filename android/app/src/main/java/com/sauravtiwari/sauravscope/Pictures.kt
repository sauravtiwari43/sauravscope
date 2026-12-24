package com.sauravtiwari.sauravscope

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Shader
import android.media.ThumbnailUtils
import android.os.Build
import android.util.LruCache
import android.util.Size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

class Picture(val bitmap: Bitmap) { val shader = BitmapShader(bitmap, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP) }

/** Small pictures of image files, made in the background and kept in memory only. */
class Pictures(private val scope: CoroutineScope) {
    private val kept = LruCache<String, Picture>(160)
    private val asked = HashSet<String>()
    private val worker = Dispatchers.IO.limitedParallelism(2)
    /** Grows when a picture arrives, so what is on screen is drawn again. */
    var arrived by mutableIntStateOf(0); private set

    /** The picture if it is ready; otherwise it is on its way. Main thread only. */
    fun get(path: String): Picture? {
        kept.get(path)?.let { return it }
        // Each file is tried once, so a broken one costs nothing more.
        if (asked.size > 4000) asked.clear()
        if (asked.add(path)) scope.launch {
            val made = withContext(worker) { make(path, 256) } ?: return@launch
            kept.put(path, Picture(made))
            arrived++
        }
        return null
    }

    fun clear() { kept.evictAll(); asked.clear() }

    companion object {
        fun make(path: String, side: Int): Bitmap? = try {
            if (Build.VERSION.SDK_INT >= 29) ThumbnailUtils.createImageThumbnail(File(path), Size(side, side), null)
            else {
                val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeFile(path, o)
                o.inSampleSize = Integer.highestOneBit(maxOf(1, minOf(o.outWidth, o.outHeight) / side))
                o.inJustDecodeBounds = false
                BitmapFactory.decodeFile(path, o)
            }
        } catch (_: Exception) { null } catch (_: OutOfMemoryError) { null }
    }
}
