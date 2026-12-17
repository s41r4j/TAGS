package app.tags

import android.app.Application
import android.content.Context
import app.tags.ai.Engine
import app.tags.ai.Meaning
import app.tags.data.Db
import app.tags.index.IndexWorker
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.video.VideoFrameDecoder

class TagsApp : Application(), SingletonImageLoader.Factory {
    val db by lazy { Db(this) }
    val engine by lazy { Engine(this, db) }
    /** Search by meaning, in the full APK only. */
    val meaning: Meaning? by lazy { if (Meaning.available(this)) Meaning(this, db) else null }
    val settings by lazy { Settings(this) }

    override fun onCreate() {
        super.onCreate()
        IndexWorker.channel(this)
    }

    override fun newImageLoader(context: PlatformContext): ImageLoader =
        ImageLoader.Builder(context)
            .components {
                add(ThumbFetcher.Factory())
                add(ThumbKeyer())
                add(VideoFrameDecoder.Factory())
            }
            .build()

    companion object {
        fun get(context: Context): TagsApp = context.applicationContext as TagsApp
    }
}

/** The few choices Tags remembers. */
class Settings(context: Context) {
    private val p = context.getSharedPreferences("settings", Context.MODE_PRIVATE)

    var onlyCharging: Boolean
        get() = p.getBoolean("only_charging", false)
        set(v) = p.edit().putBoolean("only_charging", v).apply()

    /** Videos indexed before 0.0.5 had their place hidden by Android; read once again. */
    var videoPlacesRead: Boolean
        get() = p.getBoolean("video_places_read", false)
        set(v) = p.edit().putBoolean("video_places_read", v).apply()

    /** Check every item for hidden content once the tagging and reading are done. */
    var checkHidden: Boolean
        get() = p.getBoolean("check_hidden", true)
        set(v) = p.edit().putBoolean("check_hidden", v).apply()

    var paused: Boolean
        get() = p.getBoolean("paused", false)
        set(v) = p.edit().putBoolean("paused", v).apply()

    var onboarded: Boolean
        get() = p.getBoolean("onboarded", false)
        set(v) = p.edit().putBoolean("onboarded", v).apply()

    /** Android's photo dialog has been shown at least once (so a missing rationale means "Don't allow" for good). */
    var askedAccess: Boolean
        get() = p.getBoolean("asked_access", false)
        set(v) = p.edit().putBoolean("asked_access", v).apply()

    var columns: Int
        get() = p.getInt("columns", 4)
        set(v) = p.edit().putInt("columns", v).apply()
}
