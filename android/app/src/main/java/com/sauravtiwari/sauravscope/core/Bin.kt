package com.sauravtiwari.sauravscope.core

import java.io.File
import java.io.IOException
import java.nio.file.FileVisitResult
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.SimpleFileVisitor
import java.nio.file.attribute.BasicFileAttributes
import java.util.UUID

/**
 * A recycle bin on one storage volume, since Android has none for ordinary files.
 * Items are moved, never copied, so putting something in or back is instant and
 * cannot half-finish. Each item is `<id>/item` plus `<id>/origin` with its old path.
 */
class Bin(private val volume: File) {
    val dir = File(volume, NAME)

    class Item(val id: String, val origin: File, val stored: File, val deletedAt: Long)

    /** Moves [file] here, or throws and leaves it where it was. */
    fun put(file: File): Item {
        val inside = file.absolutePath.startsWith(volume.absolutePath + File.separator)
        if (!inside || isProtected(file.relativeTo(volume).invariantSeparatorsPath)) throw IOException("This item cannot be moved to the bin.")
        if (!file.exists()) throw IOException("It is no longer there.")
        val id = UUID.randomUUID().toString()
        val slot = File(dir, id)
        if (!slot.mkdirs()) throw IOException("The bin could not be created.")
        // Keeps binned photos and music out of galleries and players.
        File(dir, ".nomedia").createNewFile()
        val item = File(slot, "item")
        try {
            File(slot, "origin").writeText(file.absolutePath)
            if (!file.renameTo(item)) throw IOException("Android did not allow moving it.")
        } catch (e: IOException) {
            if (!item.exists()) slot.deleteRecursively()
            throw e
        }
        return Item(id, file, item, slot.lastModified())
    }

    fun items(): List<Item> = dir.listFiles().orEmpty().mapNotNull { slot ->
        val stored = File(slot, "item")
        val origin = File(slot, "origin")
        if (!stored.exists() || !origin.isFile) null else Item(slot.name, File(origin.readText()), stored, slot.lastModified())
    }.sortedByDescending { it.deletedAt }

    /** Puts an item back, next to a newer file of the same name if there is one. */
    fun restore(item: Item): File {
        val folder = item.origin.parentFile ?: throw IOException("Its old folder is unknown.")
        if (!folder.isDirectory && !folder.mkdirs()) throw IOException("Its old folder could not be made again.")
        var target = item.origin
        var n = 1
        while (target.exists()) {
            val ext = item.origin.extension.let { if (it.isEmpty() || item.stored.isDirectory) "" else ".$it" }
            target = File(folder, item.origin.name.removeSuffix(ext) + " (${n++})" + ext)
        }
        if (!item.stored.renameTo(target)) throw IOException("Android did not allow moving it back.")
        File(dir, item.id).deleteRecursively()
        return target
    }

    /** Deletes binned items for good. */
    fun erase(items: List<Item>): Boolean = items.map { File(dir, it.id).deleteRecursively() }.all { it }

    /** Deletes a file or folder for good, without going through the bin. Links are removed, not followed. */
    fun eraseNow(file: File) {
        val inside = file.absolutePath.startsWith(volume.absolutePath + File.separator)
        if (!inside || isProtected(file.relativeTo(volume).invariantSeparatorsPath)) throw IOException("Android needs this item.")
        if (!Files.exists(file.toPath(), LinkOption.NOFOLLOW_LINKS)) throw IOException("It is no longer there.")
        Files.walkFileTree(file.toPath(), object : SimpleFileVisitor<Path>() {
            override fun visitFile(p: Path, a: BasicFileAttributes): FileVisitResult { Files.delete(p); return FileVisitResult.CONTINUE }
            override fun postVisitDirectory(p: Path, e: IOException?): FileVisitResult { e?.let { throw it }; Files.delete(p); return FileVisitResult.CONTINUE }
        })
    }

    companion object {
        const val NAME = ".SauravScopeBin"
        private val standard = setOf(
            "android", "alarms", "audiobooks", "dcim", "documents", "download", "movies", "music",
            "notifications", "pictures", "podcasts", "recordings", "ringtones",
        )

        /** Folders Android itself relies on. [path] is relative to the volume. */
        fun isProtected(path: String): Boolean {
            val parts = path.lowercase().split('/').filter { it.isNotEmpty() }
            return when {
                parts.isEmpty() || ".." in parts || parts[0] == NAME.lowercase() -> true
                parts.size == 1 -> parts[0] in standard
                else -> parts.size == 2 && parts[0] == "android"
            }
        }
    }
}
