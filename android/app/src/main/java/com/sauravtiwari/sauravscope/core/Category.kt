package com.sauravtiwari.sauravscope.core

/** File-type groups. Colours follow the group, never its rank. */
enum class Category(val label: String, val keyword: String) {
    VIDEO("Video", "video"),
    ARCHIVE("Archives", "archive"),
    IMAGE("Images", "image"),
    DOCUMENT("Documents", "document"),
    AUDIO("Audio", "audio"),
    CODE("Code and data", "code"),
    APP("Apps", "app"),
    SYSTEM("System and backups", "system"),
    OTHER("Other", "other");

    companion object {
        private val byExt: Map<String, Category> = buildMap {
            fun add(c: Category, names: String) = names.split(' ').forEach { put(it, c) }
            add(VIDEO, "mp4 mkv avi mov wmv webm m4v mpg mpeg flv 3gp 3g2 ts m2ts mts vob ogv insv")
            add(ARCHIVE, "zip rar 7z gz tar xz bz2 zst tgz cab jar obb br")
            add(IMAGE, "jpg jpeg png gif bmp webp heic heif tif tiff raw dng cr2 cr3 nef arw psd svg ico avif thumb")
            add(DOCUMENT, "pdf doc docx xls xlsx ppt pptx txt md rtf odt ods odp epub mobi csv eml tex vcf ics")
            add(AUDIO, "mp3 wav flac aac ogg oga m4a wma opus aiff mid amr awb")
            add(CODE, "json xml html css js kt java py c cpp h rs sql db sqlite sqlite3 yaml yml toml so dex gguf tflite onnx")
            add(APP, "apk apks xapk apkm aab exe msi")
            add(SYSTEM, "img iso bin dat log tmp bak cache crypt12 crypt14 crypt15 dmp nomedia ttf otf")
        }

        /** [ext] must be lower case and without the dot. */
        fun of(ext: String): Category = byExt[ext] ?: OTHER

        fun fromKeyword(word: String): Category? {
            val w = word.trimEnd('s')
            return entries.find { it.keyword == w } ?: when (w) {
                "movie" -> VIDEO
                "photo", "picture" -> IMAGE
                "music", "sound" -> AUDIO
                "doc", "text" -> DOCUMENT
                "zip" -> ARCHIVE
                "data" -> CODE
                "apk" -> APP
                "backup" -> SYSTEM
                else -> null
            }
        }
    }
}

/** Lower-case extension without the dot; empty if there is no usable one. */
fun extensionOf(name: String): String {
    val dot = name.lastIndexOf('.')
    if (dot <= 0 || dot == name.length - 1 || name.length - dot > 17) return ""
    val e = name.substring(dot + 1)
    return if (' ' in e) "" else e.lowercase()
}
