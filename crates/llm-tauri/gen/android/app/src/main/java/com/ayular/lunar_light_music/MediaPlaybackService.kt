package com.ayular.lunar_light_music

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.support.v4.media.MediaMetadataCompat
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.media.app.NotificationCompat.MediaStyle
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

class MediaPlaybackService : Service() {
  private lateinit var mediaSession: MediaSessionCompat
  private lateinit var notificationManager: NotificationManager
  private lateinit var audioManager: AudioManager
  private val mainHandler = Handler(Looper.getMainLooper())
  private val imageExecutor = Executors.newSingleThreadExecutor()

  /** Keeps the CPU on between two songs too, when no audio holds it. */
  private val wakeLock by lazy {
    (getSystemService(Context.POWER_SERVICE) as PowerManager)
      .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "LunarLightMusic:playback")
      .apply { setReferenceCounted(false) }
  }

  /** Keeps Wi-Fi out of power saving, only while a song is being waited for. */
  @Suppress("DEPRECATION")
  private val wifiLock by lazy {
    (applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager)
      .createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "LunarLightMusic:loading")
      .apply { setReferenceCounted(false) }
  }

  private var audioFocusRequest: AudioFocusRequest? = null
  private var hasAudioFocus = false
  private var resumeOnFocusGain = false
  private var noisyReceiverRegistered = false
  private var isForeground = false
  private var isPublished = false

  private var currentTitle = ""
  private var currentArtist = ""
  private var currentAlbum = ""
  private var currentThumbnailUrl = ""
  private var currentStatusCode = 0
  private var currentPositionMs = 0L
  private var currentDurationMs = 0L

  private var cachedArtworkUrl: String? = null
  private var cachedArtwork: Bitmap? = null

  private val focusChangeListener = AudioManager.OnAudioFocusChangeListener { focusChange ->
    when (focusChange) {
      AudioManager.AUDIOFOCUS_LOSS -> {
        hasAudioFocus = false
        resumeOnFocusGain = false
        if (isPlayingOrLoading()) {
          MediaBridge.safeAction("pause")
        }
      }
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
        hasAudioFocus = false
        resumeOnFocusGain = isPlayingOrLoading()
        if (resumeOnFocusGain) {
          MediaBridge.safeAction("pause")
        }
      }
      AudioManager.AUDIOFOCUS_GAIN -> {
        hasAudioFocus = true
        if (resumeOnFocusGain) {
          resumeOnFocusGain = false
          MediaBridge.safeAction("play")
        }
      }
    }
  }

  private val becomingNoisyReceiver = object : BroadcastReceiver() {
    override fun onReceive(context: Context?, intent: Intent?) {
      if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY && currentStatusCode == STATUS_PLAYING) {
        resumeOnFocusGain = false
        MediaBridge.safeAction("pause")
      }
    }
  }

  /** A track that is still loading would start over the call that took the focus. */
  private fun isPlayingOrLoading() =
    currentStatusCode == STATUS_PLAYING || currentStatusCode == STATUS_LOADING

  override fun onCreate() {
    super.onCreate()
    MediaBridge.activeService = this
    notificationManager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
    audioManager = getSystemService(Context.AUDIO_SERVICE) as AudioManager
    createNotificationChannel()

    mediaSession = MediaSessionCompat(this, "LunarLightMusic").apply {
      setCallback(object : MediaSessionCompat.Callback() {
        override fun onPlay() {
          MediaBridge.safeAction("play")
        }

        override fun onPause() {
          resumeOnFocusGain = false
          MediaBridge.safeAction("pause")
        }

        override fun onSkipToNext() {
          MediaBridge.safeAction("next")
        }

        override fun onSkipToPrevious() {
          MediaBridge.safeAction("prev")
        }

        override fun onStop() {
          resumeOnFocusGain = false
          MediaBridge.safeAction("stop")
        }

        override fun onSeekTo(pos: Long) {
          MediaBridge.safeAction("seek:$pos")
        }
      })
      isActive = true
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent == null) return START_NOT_STICKY

    when (intent.action) {
      ACTION_PREV -> {
        MediaBridge.safeAction("prev")
        return START_NOT_STICKY
      }
      ACTION_TOGGLE -> {
        if (currentStatusCode == STATUS_PLAYING) {
          resumeOnFocusGain = false
          MediaBridge.safeAction("pause")
        } else {
          MediaBridge.safeAction("play")
        }
        return START_NOT_STICKY
      }
      ACTION_NEXT -> {
        MediaBridge.safeAction("next")
        return START_NOT_STICKY
      }
      ACTION_STOP -> {
        resumeOnFocusGain = false
        MediaBridge.safeAction("stop")
        stopPlaybackService()
        return START_NOT_STICKY
      }
    }

    val title = intent.getStringExtra(EXTRA_TITLE) ?: currentTitle
    val artist = intent.getStringExtra(EXTRA_ARTIST) ?: currentArtist
    val album = intent.getStringExtra(EXTRA_ALBUM) ?: currentAlbum
    val thumbnailUrl = intent.getStringExtra(EXTRA_THUMBNAIL_URL) ?: currentThumbnailUrl
    val statusCode = intent.getIntExtra(EXTRA_STATUS_CODE, currentStatusCode)
    val positionMs = intent.getLongExtra(EXTRA_POSITION_MS, currentPositionMs)
    val durationMs = intent.getLongExtra(EXTRA_DURATION_MS, currentDurationMs)

    updateState(title, artist, album, thumbnailUrl, statusCode, positionMs, durationMs)
    return START_NOT_STICKY
  }

  override fun onBind(intent: Intent?): IBinder? = null

  private fun holdLocks(statusCode: Int, renew: Boolean = false) {
    runCatching {
      when {
        // The time limit only matters if a release is ever missed: each song renews it.
        statusCode == STATUS_PLAYING || statusCode == STATUS_LOADING ->
          if (renew || !wakeLock.isHeld) wakeLock.acquire(WAKE_LOCK_MS)
        !wakeLock.isHeld -> {}
        // A song has ended: the next one is about to be started.
        statusCode != STATUS_PAUSED && renew -> wakeLock.acquire(BETWEEN_SONGS_MS)
        else -> wakeLock.release()
      }
      if (statusCode == STATUS_LOADING) wifiLock.acquire() else if (wifiLock.isHeld) wifiLock.release()
    }
  }

  override fun onDestroy() {
    MediaBridge.activeService = null
    holdLocks(0)
    unregisterNoisyReceiver()
    abandonAudioFocus()
    mediaSession.isActive = false
    mediaSession.release()
    imageExecutor.shutdownNow()
    super.onDestroy()
  }

  fun updateState(
    title: String,
    artist: String,
    album: String,
    thumbnailUrl: String,
    statusCode: Int,
    positionMs: Long,
    durationMs: Long,
  ) {
    mainHandler.post {
      val previousUrl = currentThumbnailUrl
      val onlyPositionChanged = isPublished &&
        title == currentTitle && artist == currentArtist && album == currentAlbum &&
        thumbnailUrl == previousUrl && statusCode == currentStatusCode &&
        durationMs.coerceAtLeast(0L) == currentDurationMs
      currentTitle = title
      currentArtist = artist
      currentAlbum = album
      currentThumbnailUrl = thumbnailUrl
      currentStatusCode = statusCode
      currentPositionMs = positionMs.coerceAtLeast(0L)
      currentDurationMs = durationMs.coerceAtLeast(0L)

      holdLocks(statusCode, renew = !onlyPositionChanged)

      if (onlyPositionChanged) {
        publishPlaybackState()
        return@post
      }

      if (statusCode == STATUS_PLAYING) {
        requestAudioFocusIfNeeded()
        registerNoisyReceiver()
      } else {
        unregisterNoisyReceiver()
      }

      if (thumbnailUrl.isNotEmpty() && thumbnailUrl != previousUrl && thumbnailUrl != cachedArtworkUrl) {
        fetchArtwork(thumbnailUrl)
      } else if (thumbnailUrl.isEmpty()) {
        cachedArtworkUrl = null
        cachedArtwork = null
      }

      publishSessionAndNotification()
    }
  }

  fun stopPlaybackService() {
    mainHandler.post {
      holdLocks(0)
      unregisterNoisyReceiver()
      abandonAudioFocus()
      if (isForeground) {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        isForeground = false
      }
      notificationManager.cancel(NOTIFICATION_ID)
      stopSelf()
    }
  }

  /** Position and play state alone: no artwork copy and no notification rebuild. */
  private fun publishPlaybackState() {
    val pbState = when (currentStatusCode) {
      STATUS_PLAYING -> PlaybackStateCompat.STATE_PLAYING
      STATUS_PAUSED -> PlaybackStateCompat.STATE_PAUSED
      STATUS_LOADING -> PlaybackStateCompat.STATE_BUFFERING
      else -> PlaybackStateCompat.STATE_STOPPED
    }
    val playbackSpeed = if (currentStatusCode == STATUS_PLAYING) 1.0f else 0.0f
    val actions = PlaybackStateCompat.ACTION_PLAY or
      PlaybackStateCompat.ACTION_PAUSE or
      PlaybackStateCompat.ACTION_PLAY_PAUSE or
      PlaybackStateCompat.ACTION_SKIP_TO_NEXT or
      PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS or
      PlaybackStateCompat.ACTION_STOP or
      PlaybackStateCompat.ACTION_SEEK_TO

    mediaSession.setPlaybackState(
      PlaybackStateCompat.Builder()
        .setActions(actions)
        .setState(pbState, currentPositionMs, playbackSpeed)
        .build()
    )
  }

  private fun publishSessionAndNotification() {
    isPublished = true
    publishPlaybackState()

    val metadataBuilder = MediaMetadataCompat.Builder()
      .putString(MediaMetadataCompat.METADATA_KEY_TITLE, currentTitle)
      .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, currentArtist)
      .putString(MediaMetadataCompat.METADATA_KEY_ALBUM, currentAlbum)
      .putLong(MediaMetadataCompat.METADATA_KEY_DURATION, currentDurationMs)
    cachedArtwork?.let {
      metadataBuilder.putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, it)
      metadataBuilder.putBitmap(MediaMetadataCompat.METADATA_KEY_ART, it)
    }
    mediaSession.setMetadata(metadataBuilder.build())

    val notification = buildNotification()
    if (currentStatusCode == STATUS_PLAYING) {
      val fgType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
      } else {
        0
      }
      // Android can refuse this to an app in the background; the music goes on all the same.
      isForeground = runCatching {
        ServiceCompat.startForeground(this, NOTIFICATION_ID, notification, fgType)
      }.onFailure { notificationManager.notify(NOTIFICATION_ID, notification) }.isSuccess
    } else if (currentStatusCode == STATUS_PAUSED) {
      notificationManager.notify(NOTIFICATION_ID, notification)
      // After a call it goes on by itself, which only a service still in front may do.
      if (isForeground && !resumeOnFocusGain) {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_DETACH)
        isForeground = false
      }
    } else {
      notificationManager.notify(NOTIFICATION_ID, notification)
    }
  }

  private fun buildNotification(): Notification {
    val openIntent = Intent(this, MainActivity::class.java).apply {
      flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
    }
    val contentIntent = PendingIntent.getActivity(
      this,
      0,
      openIntent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    val prevIntent = servicePendingIntent(ACTION_PREV, 1)
    val toggleIntent = servicePendingIntent(ACTION_TOGGLE, 2)
    val nextIntent = servicePendingIntent(ACTION_NEXT, 3)

    val isPlaying = currentStatusCode == STATUS_PLAYING
    val toggleIcon = if (isPlaying) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play
    val toggleLabel = if (isPlaying) "Pause" else "Play"

    val builder = NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(android.R.drawable.ic_media_play)
      .setContentTitle(currentTitle.ifEmpty { getString(R.string.app_name) })
      .setContentText(currentArtist)
      .setSubText(currentAlbum.takeIf { it.isNotEmpty() })
      .setContentIntent(contentIntent)
      .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
      .setOnlyAlertOnce(true)
      .setOngoing(isPlaying)
      .addAction(android.R.drawable.ic_media_previous, "Previous", prevIntent)
      .addAction(toggleIcon, toggleLabel, toggleIntent)
      .addAction(android.R.drawable.ic_media_next, "Next", nextIntent)
      .setStyle(
        MediaStyle()
          .setMediaSession(mediaSession.sessionToken)
          .setShowActionsInCompactView(0, 1, 2)
      )

    cachedArtwork?.let { builder.setLargeIcon(it) }
    return builder.build()
  }

  private fun servicePendingIntent(action: String, requestCode: Int): PendingIntent {
    val intent = Intent(this, MediaPlaybackService::class.java).setAction(action)
    return PendingIntent.getService(
      this,
      requestCode,
      intent,
      PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )
  }

  private fun createNotificationChannel() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val channel = NotificationChannel(
        CHANNEL_ID,
        "Playback Controls",
        NotificationManager.IMPORTANCE_LOW,
      ).apply {
        description = "Media playback controls and now playing status"
        setShowBadge(false)
        setSound(null, null)
        enableVibration(false)
      }
      notificationManager.createNotificationChannel(channel)
    }
  }

  private fun requestAudioFocusIfNeeded() {
    if (hasAudioFocus) return
    val result = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      val attrs = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
        .build()
      val req = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(attrs)
        .setOnAudioFocusChangeListener(focusChangeListener)
        .build()
      audioFocusRequest = req
      audioManager.requestAudioFocus(req)
    } else {
      @Suppress("DEPRECATION")
      audioManager.requestAudioFocus(
        focusChangeListener,
        AudioManager.STREAM_MUSIC,
        AudioManager.AUDIOFOCUS_GAIN,
      )
    }
    hasAudioFocus = (result == AudioManager.AUDIOFOCUS_REQUEST_GRANTED)
  }

  private fun abandonAudioFocus() {
    if (!hasAudioFocus && audioFocusRequest == null) return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      audioFocusRequest?.let { audioManager.abandonAudioFocusRequest(it) }
      audioFocusRequest = null
    } else {
      @Suppress("DEPRECATION")
      audioManager.abandonAudioFocus(focusChangeListener)
    }
    hasAudioFocus = false
  }

  private fun registerNoisyReceiver() {
    if (noisyReceiverRegistered) return
    val filter = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
    ContextCompat.registerReceiver(
      this,
      becomingNoisyReceiver,
      filter,
      ContextCompat.RECEIVER_NOT_EXPORTED,
    )
    noisyReceiverRegistered = true
  }

  private fun unregisterNoisyReceiver() {
    if (!noisyReceiverRegistered) return
    try {
      unregisterReceiver(becomingNoisyReceiver)
    } catch (_: Throwable) {
      // Ignore if already unregistered.
    }
    noisyReceiverRegistered = false
  }

  private fun fetchArtwork(urlString: String) {
    cachedArtworkUrl = urlString
    imageExecutor.execute {
      val bitmap = try {
        val conn = (URL(urlString).openConnection() as HttpURLConnection).apply {
          connectTimeout = 5000
          readTimeout = 5000
          instanceFollowRedirects = true
        }
        try {
          conn.inputStream.use { stream -> BitmapFactory.decodeStream(stream) }
        } finally {
          conn.disconnect()
        }
      } catch (_: Throwable) {
        null
      }
      mainHandler.post {
        if (currentThumbnailUrl == urlString) {
          // On failure drop the previous track's artwork instead of keeping it.
          cachedArtwork = bitmap
          if (bitmap == null) cachedArtworkUrl = null
          publishSessionAndNotification()
        }
      }
    }
  }

  companion object {
    private const val WAKE_LOCK_MS = 30 * 60 * 1000L
    private const val BETWEEN_SONGS_MS = 15_000L
    const val CHANNEL_ID = "lunar_playback"
    const val NOTIFICATION_ID = 4101

    // Status codes sent by android_media.rs; 0 means stopped.
    const val STATUS_PLAYING = 1
    const val STATUS_PAUSED = 2
    const val STATUS_LOADING = 3

    const val ACTION_PREV = "com.ayular.lunar_light_music.ACTION_PREV"
    const val ACTION_TOGGLE = "com.ayular.lunar_light_music.ACTION_TOGGLE"
    const val ACTION_NEXT = "com.ayular.lunar_light_music.ACTION_NEXT"
    const val ACTION_STOP = "com.ayular.lunar_light_music.ACTION_STOP"

    const val EXTRA_TITLE = "title"
    const val EXTRA_ARTIST = "artist"
    const val EXTRA_ALBUM = "album"
    const val EXTRA_THUMBNAIL_URL = "thumbnailUrl"
    const val EXTRA_STATUS_CODE = "statusCode"
    const val EXTRA_POSITION_MS = "positionMs"
    const val EXTRA_DURATION_MS = "durationMs"
  }
}
