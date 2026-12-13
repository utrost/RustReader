package org.rustreader.app;

import android.app.*;
import android.content.*;
import android.net.Uri;
import android.os.*;
import android.view.*;
import android.widget.*;
import java.io.File;
import java.util.ArrayList;
import java.util.Locale;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;

// Instrumentation runs inside the target process so all page rendering and native decoding
// use the installed APK. The probe only operates on the dedicated benchmark document.
public final class TabletBenchmark extends Instrumentation {
  private Bundle args;
  private volatile FixedActivity activity;
  private Uri uri;
  private final StringBuilder rows = new StringBuilder();

  @Override
  public void onCreate(Bundle arguments) {
    super.onCreate(arguments);
    args = arguments;
    start();
  }

  @Override
  public void onStart() {
    Bundle result = new Bundle();
    SharedPreferences app = Positions.app(getTargetContext());
    String previous = app.getString("last", null);
    int status = Activity.RESULT_OK;
    try {
      execute(result);
    } catch (Throwable t) {
      result.putString("error", android.util.Log.getStackTraceString(t));
      status = Activity.RESULT_CANCELED;
    } finally {
      if (previous == null) app.edit().remove("last").commit();
      else app.edit().putString("last", previous).commit();
    }
    finish(status, result);
  }

  private void execute(Bundle result) throws Exception {
    if ("pdf-resume".equals(args.getString("mode"))) {
      result.putString("verified", PdfResumeCheck.verify(getTargetContext()));
      return;
    }
    if ("gestures".equals(args.getString("mode"))) {
      for (boolean pdf : new boolean[] {false, true}) {
        File file =
            File.createTempFile(
                "rustreader-spread-", pdf ? ".pdf" : ".cbz", getTargetContext().getCacheDir());
        uri = Uri.fromFile(file);
        try {
          SpreadFixture.write(file, pdf);
          verifyGestures();
        } finally {
          if (activity != null && !activity.isDestroyed()) close();
          getTargetContext().deleteSharedPreferences("position-" + Positions.hash(uri.toString()));
          file.delete();
        }
      }
      result.putString(
          "verified",
          "CBZ and PDF: wheel, Space, cover, page colors, natural order, pinch, rotation, final"
              + " unpaired page, fitted reopen");
      return;
    }
    String name = args.getString("file", "");
    if (!name.matches("benchmark\\.(pdf|cbz|cbr)"))
      throw new IllegalArgumentException("Use benchmark.pdf, benchmark.cbz or benchmark.cbr");
    File dir = getTargetContext().getExternalFilesDir(null);
    File file = new File(dir, name);
    if (!file.isFile()) throw new IllegalStateException("Stage the file at " + file);
    uri = Uri.fromFile(file);
    if ("margin-timing".equals(args.getString("mode"))) {
      try (FixedDocument doc = new FixedDocument(getTargetContext(), uri)) {
        for (int page = 0; page < Math.min(doc.count, 3); page++) {
          long start = System.nanoTime();
          FixedDocument.PageImage[] pages = doc.render(page, page + 1, 1080, 1800, 1, false);
          if (pages[0].bitmap == null) throw new AssertionError("Page could not be rendered");
          record(page + 1, "render", start);
          start = System.nanoTime();
          float[] first = doc.cropped(page, pages, 0)[0].crop;
          record(page + 1, "first_crop", start);
          start = System.nanoTime();
          float[] again = doc.cropped(page, pages, 0)[0].crop;
          record(page + 1, "cached_crop", start);
          if (!java.util.Arrays.equals(first, again))
            throw new AssertionError("Revisit changed crop");
        }
      }
      result.putString("timings", rows.toString());
      return;
    }
    if ("pdf-profile".equals(args.getString("mode"))) {
      int end = Integer.parseInt(args.getString("last", "0"));
      if (end < 2) throw new IllegalArgumentException("Supply the last physical page of a spread");
      long start = System.nanoTime();
      try (ParcelFileDescriptor input =
              ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
          android.graphics.pdf.PdfRenderer renderer = new android.graphics.pdf.PdfRenderer(input)) {
        record(1, "open_document", start);
        for (int p = end - 2; p < end; p++) {
          start = System.nanoTime();
          try (android.graphics.pdf.PdfRenderer.Page page = renderer.openPage(p)) {
            int pageWidth = page.getWidth(), pageHeight = page.getHeight();
            record(p + 1, "parse", start);
            start = System.nanoTime();
            android.graphics.Bitmap image =
                android.graphics.Bitmap.createBitmap(
                    600,
                    Math.max(1, Math.round(600f * pageHeight / pageWidth)),
                    android.graphics.Bitmap.Config.ARGB_8888);
            image.eraseColor(android.graphics.Color.WHITE);
            page.render(
                image, null, null, android.graphics.pdf.PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
            record(p + 1, "raster", start);
            image.recycle();
          }
        }
      }
      result.putString("timings", rows.toString());
      return;
    }
    if ("pdf-spread".equals(args.getString("mode"))) {
      int end = Integer.parseInt(args.getString("last", "0"));
      if (end < 3)
        throw new IllegalArgumentException("Supply the printed spread's last physical page");
      int first = end % 2 == 0 ? end - 1 : end - 2;
      boolean reopen = "resume".equals(args.getString("phase"));
      if (!reopen) {
        reset();
        Positions.book(getTargetContext(), uri.toString())
            .edit()
            .putBoolean("spread", true)
            .commit();
      }
      long start = System.nanoTime();
      launch();
      if (!reopen) {
        recordDraws(1, "open", start, 0, 1);
        java.util.concurrent.atomic.AtomicInteger count =
            new java.util.concurrent.atomic.AtomicInteger();
        runOnMainSync(() -> count.set(activity.pageCount()));
        if (end > count.get() || (end % 2 == 0 && end != count.get()))
          throw new IllegalArgumentException(
              "Expected the last physical page of a spread in this PDF");
        start = System.nanoTime();
        runOnMainSync(() -> activity.goToPage(end));
      }
      recordDraws(1, reopen ? "fresh_process_reopen" : "first_jump", start, first, end);
      SpreadView displayed = surface();
      java.security.MessageDigest digest = java.security.MessageDigest.getInstance("SHA-256");
      StringBuilder sizes = new StringBuilder();
      for (int page = first; page < end; page++) {
        final int index = page;
        java.util.concurrent.atomic.AtomicReference<android.graphics.Bitmap> bitmap =
            new java.util.concurrent.atomic.AtomicReference<>();
        runOnMainSync(() -> bitmap.set(displayed.visiblePage(index)));
        android.graphics.Bitmap image = bitmap.get();
        if (image == null) throw new AssertionError("Page missing from rendered spread");
        if (sizes.length() > 0) sizes.append(", ");
        sizes.append(image.getWidth()).append('x').append(image.getHeight());
        digest.update(
            java.nio.ByteBuffer.allocate(8)
                .putInt(image.getWidth())
                .putInt(image.getHeight())
                .array());
        java.nio.ByteBuffer pixels = java.nio.ByteBuffer.allocate(image.getByteCount());
        image.copyPixelsToBuffer(pixels);
        digest.update(pixels.array());
      }
      result.putString("raster_sizes", sizes.toString());
      result.putString(
          "pixels",
          android.util.Base64.encodeToString(digest.digest(), android.util.Base64.NO_WRAP));
      result.putString("timings", rows.toString());
      close();
      return;
    }
    if ("late".equals(args.getString("mode"))) {
      int last = Integer.parseInt(args.getString("last", "0"));
      if (last < 4) throw new IllegalArgumentException("Supply the document's page count");
      reset();
      long start = System.nanoTime();
      launch();
      await("1");
      record(1, "open", start);
      runOnMainSync(() -> activity.setLayout(1));
      start = System.nanoTime();
      runOnMainSync(() -> activity.goToPage(last));
      String spread = last % 2 == 0 ? Integer.toString(last) : (last - 1) + "–" + last;
      await(spread);
      record(1, "jump_last", start);
      close();
      for (int i = 1; i <= 3; i++) {
        start = System.nanoTime();
        launch();
        await(spread);
        record(i, "reopen_last", start);
        close();
      }
      result.putString("timings", rows.toString());
      return;
    }
    if ("endurance".equals(args.getString("mode"))) {
      endurance(result, dir);
      return;
    }
    for (int trial = 1; trial <= 3; trial++) {
      reset();
      trial(trial);
    }
    result.putString("timings", rows.toString());
  }

  private void reset() {
    SharedPreferences.Editor legacy = getTargetContext().getSharedPreferences("reader", 0).edit();
    SharedPreferences.Editor reset = Positions.book(getTargetContext(), uri.toString()).edit();
    for (String key :
        new String[] {
          "page",
          "spread",
          "fitPage",
          "x",
          "y",
          "zoom",
          "autoSpread",
          "pairCover",
          "rtl",
          "continuous",
          "crop"
        }) {
      legacy.remove(uri + "#" + key);
      reset.remove(key);
    }
    legacy.commit();
    reset.commit();
  }

  private void trial(int trial) {
    long start = System.nanoTime();
    launch();
    recordDraws(trial, "open", start, 0, 1);
    java.util.concurrent.atomic.AtomicInteger count =
        new java.util.concurrent.atomic.AtomicInteger();
    runOnMainSync(() -> count.set(activity.pageCount()));
    if (count.get() < 23)
      throw new IllegalArgumentException(
          "The fixed-layout benchmark needs at least 23 pages; this book has " + count.get());

    start = System.nanoTime();
    runOnMainSync(() -> activity.goToPage(20));
    recordDraws(trial, "to20", start, 19, 20);
    start = System.nanoTime();
    runOnMainSync(() -> activity.setLayout(1));
    recordDraws(trial, "spread", start, 19, 21);
    start = System.nanoTime();
    click("Next page");
    recordDraws(trial, "turn_spread", start, 21, 23);
    close();
    start = System.nanoTime();
    launch();
    recordDraws(trial, "resume", start, 21, 23);
    close();
  }

  // Exercise renderer destruction and descriptor ownership for many books in
  // one Android process. Report samples via instrumentation status as we go.
  private void endurance(Bundle result, File dir) {
    int minutes = Integer.parseInt(args.getString("minutes", "30"));
    if (minutes < 1 || minutes > 480) throw new IllegalArgumentException("minutes must be 1–480");
    File[] documents =
        dir.listFiles((parent, name) -> name.matches("benchmark(?:-[1-5])?\\.(?:pdf|cbz|cbr)"));
    if (documents == null || documents.length == 0)
      throw new IllegalArgumentException("Missing benchmark files");
    java.util.Arrays.sort(documents, (a, b) -> a.getName().compareTo(b.getName()));
    long until = SystemClock.elapsedRealtime() + minutes * 60_000L;
    int rounds = 0;
    while (SystemClock.elapsedRealtime() < until) {
      File file = documents[rounds % documents.length];
      uri = Uri.fromFile(file);
      reset();
      rows.setLength(0);
      trial(++rounds);
      if (rounds % 5 == 0) checkZoomResume(rounds);
      Bundle sample = new Bundle();
      sample.putString("document", file.getName());
      sample.putString("timings", rows.toString());
      sample.putLong("pss_kib", Debug.getPss());
      String[] fds = new File("/proc/self/fd").list();
      sample.putInt("fds", fds == null ? -1 : fds.length);
      sendStatus(1, sample);
      SystemClock.sleep(1200);
    }
    result.putInt("completed_rounds", rounds);
  }

  private void awaitInput(SpreadView surface) {
    // A readable frame can precede WindowManager's opening animation.
    // Wait for input focus before injecting the hardware event timestamps.
    long timeout = SystemClock.uptimeMillis() + 10000;
    AtomicBoolean focused = new AtomicBoolean();
    do {
      runOnMainSync(() -> focused.set(surface.hasWindowFocus() && surface.isShown()));
      if (focused.get()) break;
      SystemClock.sleep(15);
    } while (SystemClock.uptimeMillis() < timeout);
    if (!focused.get()) {
      android.view.accessibility.AccessibilityNodeInfo active =
          getUiAutomation().getRootInActiveWindow();
      String owner = active == null ? "unknown" : String.valueOf(active.getPackageName());
      throw new AssertionError(
          "Reader never received input focus; active package="
              + owner
              + ", interactive="
              + getTargetContext().getSystemService(PowerManager.class).isInteractive()
              + ", keyguard="
              + getTargetContext().getSystemService(KeyguardManager.class).isKeyguardLocked());
    }
    try {
      getUiAutomation().waitForIdle(350, 5000);
    } catch (java.util.concurrent.TimeoutException e) {
      throw new AssertionError("Reader window did not settle", e);
    }
  }

  // Exercise the same touch dispatcher used by a reader who double-taps a
  // detail, pans over it, closes the file and reopens the saved spread.
  private void checkZoomResume(int trial) {
    launch();
    await("22–23");
    SpreadView surface = surface();
    float[] location = new float[3];
    awaitInput(surface);
    StringBuilder delivered = new StringBuilder();
    runOnMainSync(
        () -> {
          int[] origin = new int[2];
          surface.getLocationOnScreen(origin);
          location[0] = origin[0] + surface.getWidth() * .63f;
          location[1] = origin[1] + surface.getHeight() * .48f;
          location[2] = surface.getWidth() * .16f;
          surface.setOnTouchListener(
              (v, event) -> {
                delivered
                    .append(event.getActionMasked())
                    .append('@')
                    .append(event.getEventTime())
                    .append('/')
                    .append(SystemClock.uptimeMillis())
                    .append(' ');
                return false;
              });
        });
    long start = System.nanoTime();
    long tap = SystemClock.uptimeMillis() - 115;
    // A physical touchscreen queues consecutive samples independently of the
    // app's draw time. A blocking injection for each sample can hold the next
    // down behind a slow frame until Android has already confirmed a single tap.
    try {
      queuePointer(tap, tap, MotionEvent.ACTION_DOWN, location[0], location[1]);
      queuePointer(tap, tap + 20, MotionEvent.ACTION_UP, location[0], location[1]);
      queuePointer(tap + 90, tap + 90, MotionEvent.ACTION_DOWN, location[0], location[1]);
      queuePointer(tap + 90, tap + 110, MotionEvent.ACTION_UP, location[0], location[1]);
      awaitZoom(surface, 2);
    } catch (AssertionError e) {
      AtomicReference<String> info = new AtomicReference<>();
      runOnMainSync(
          () ->
              info.set(
                  surface.getContentDescription()
                      + " · zoom "
                      + surface.zoom()
                      + " · applied touches "
                      + delivered));
      throw new AssertionError(info.get(), e);
    } finally {
      runOnMainSync(() -> surface.setOnTouchListener(null));
    }
    long down = SystemClock.uptimeMillis();
    pointer(down, MotionEvent.ACTION_DOWN, location[0], location[1]);
    for (int i = 1; i <= 5; i++) {
      pointer(down, MotionEvent.ACTION_MOVE, location[0] - location[2] * i / 5f, location[1]);
      SystemClock.sleep(12);
    }
    pointer(down, MotionEvent.ACTION_UP, location[0] - location[2], location[1]);
    float[] before = values(surface);
    if (before[1] <= 0) throw new AssertionError("Zoomed page did not pan");
    record(trial, "zoom_pan", start);
    close();
    start = System.nanoTime();
    launch();
    await("22–23");
    float[] after = values(surface());
    if (after[0] != 1 || after[1] != 0 || after[2] != 0 || !surface().fitsPage())
      throw new AssertionError("Reopened spread did not fit the screen");
    record(trial, "resume_fitted", start);
    close();
  }

  private void wheel(float delta) {
    SpreadView view = surface();
    runOnMainSync(() -> wheel(view, delta));
  }

  static void wheel(View view, float delta) {
    long now = SystemClock.uptimeMillis();
    MotionEvent.PointerCoords point = new MotionEvent.PointerCoords();
    point.setAxisValue(MotionEvent.AXIS_VSCROLL, delta);
    MotionEvent.PointerProperties mouse = new MotionEvent.PointerProperties();
    mouse.toolType = MotionEvent.TOOL_TYPE_MOUSE;
    MotionEvent event =
        MotionEvent.obtain(
            now,
            now,
            MotionEvent.ACTION_SCROLL,
            1,
            new MotionEvent.PointerProperties[] {mouse},
            new MotionEvent.PointerCoords[] {point},
            0,
            0,
            1,
            1,
            0,
            0,
            android.view.InputDevice.SOURCE_MOUSE,
            0);
    try {
      view.dispatchGenericMotionEvent(event);
    } finally {
      event.recycle();
    }
  }

  private void verifyWheelAndSpace() {
    wheel(-1);
    await("2");
    wheel(1);
    await("1");
    runOnMainSync(() -> attachedSurface().requestFocusFromTouch());
    sendKeyDownUpSync(KeyEvent.KEYCODE_SPACE);
    await("2");
    runOnMainSync(
        () -> {
          for (int step = 0; step < 5; step++) attachedSurface().adjustView(KeyEvent.KEYCODE_PLUS);
        });
    wheel(-1000);
    await("2");
    float bottom = values(surface())[2];
    if (bottom <= 0) throw new AssertionError("Wheel did not pan a zoomed page");
    wheel(-1);
    await("3");
    if (values(surface())[2] != 0) throw new AssertionError("Next page did not start at the top");
    wheel(1);
    await("2");
    if (Math.abs(values(surface())[2] - bottom) > .02f)
      throw new AssertionError("Previous page did not open at the bottom");
    runOnMainSync(() -> attachedSurface().fit(true));
    runOnMainSync(() -> activity.goToPage(1));
    await("1");
  }

  private void verifyGestures() {
    launch();
    await("1");
    colors(0, 0);
    verifyWheelAndSpace();
    verifyDelayedTaps();
    runOnMainSync(() -> activity.setLayout(1));
    click("Next page");
    await("2–3");
    colors(1, 2);
    SpreadView view = surface();
    awaitInput(view);
    float[] touch = new float[3];
    runOnMainSync(
        () -> {
          int[] origin = new int[2];
          view.getLocationOnScreen(origin);
          touch[0] = origin[0] + view.getWidth() * .5f;
          touch[1] = origin[1] + view.getHeight() * .5f;
          touch[2] = view.getWidth() * .16f;
        });
    long down = SystemClock.uptimeMillis();
    pointer(down, MotionEvent.ACTION_DOWN, touch[0] - touch[2], touch[1]);
    twoFingers(
        down,
        MotionEvent.ACTION_POINTER_DOWN | (1 << MotionEvent.ACTION_POINTER_INDEX_SHIFT),
        touch,
        1);
    for (int i = 1; i <= 14; i++) {
      twoFingers(down, MotionEvent.ACTION_MOVE, touch, 1 + .14f * i);
      SystemClock.sleep(12);
    }
    twoFingers(
        down,
        MotionEvent.ACTION_POINTER_UP | (1 << MotionEvent.ACTION_POINTER_INDEX_SHIFT),
        touch,
        2.96f);
    pointer(down, MotionEvent.ACTION_UP, touch[0] - touch[2] * 2.96f, touch[1]);
    float zoom = values(view)[0];
    if (zoom < 1.4f)
      throw new AssertionError("Two-finger pinch did not enlarge the spread: " + zoom);
    float[] beforeJump = values(view);
    runOnMainSync(() -> activity.goToPage(1));
    await("1");
    runOnMainSync(() -> attachedSurface().fit(false));
    click("Back to reading position");
    await("2–3");
    float[] afterBack = values(view);
    for (int i = 0; i < beforeJump.length; i++)
      if (Math.abs(beforeJump[i] - afterBack[i]) > .015f)
        throw new AssertionError("Back did not restore zoom and pan on the original spread");
    int rotation = activity.getWindowManager().getDefaultDisplay().getRotation();
    android.content.ContentResolver settings = activity.getContentResolver();
    boolean autoRotate =
        android.provider.Settings.System.getInt(
                settings, android.provider.Settings.System.ACCELEROMETER_ROTATION, 1)
            != 0;
    int userRotation =
        android.provider.Settings.System.getInt(
            settings, android.provider.Settings.System.USER_ROTATION, rotation);
    int prior = activity.getResources().getConfiguration().orientation;
    try {
      // Large-screen devices can ignore an activity's requested orientation.
      if (!getUiAutomation().setRotation((rotation + 1) % 4))
        throw new AssertionError("Could not rotate the test display");
      verifyRotatedSpread(prior, zoom);
    } finally {
      getUiAutomation()
          .setRotation(autoRotate ? android.app.UiAutomation.ROTATION_UNFREEZE : userRotation);
    }
  }

  private void verifyRotatedSpread(int prior, float zoom) {
    long timeout = SystemClock.uptimeMillis() + 10000;
    AtomicBoolean rotated = new AtomicBoolean();
    do {
      runOnMainSync(
          () -> {
            SpreadView current = attachedSurface();
            rotated.set(
                current != null
                    && activity.getResources().getConfiguration().orientation != prior
                    && current.getWidth() > 0
                    && current.getHeight() > 0
                    && (current.getWidth() > current.getHeight())
                        == (prior == android.content.res.Configuration.ORIENTATION_PORTRAIT));
          });
      if (rotated.get()) break;
      SystemClock.sleep(30);
    } while (SystemClock.uptimeMillis() < timeout);
    if (!rotated.get()) throw new AssertionError("Viewport did not rotate");
    // Coordinate input must follow the WindowManager rotation animation.
    try {
      getUiAutomation().waitForIdle(600, 5000);
    } catch (java.util.concurrent.TimeoutException e) {
      throw new AssertionError("Rotated window did not settle", e);
    }
    await("2–3");
    if (Math.abs(values(surface())[0] - zoom) > .02f)
      throw new AssertionError("Rotation moved zoom");
    runOnMainSync(() -> attachedSurface().fit(false));
    colors(1, 2);
    // Tap the right edge through the Android touch dispatcher.
    SpreadView rotatedView = surface();
    int[] origin = new int[2];
    float[] point = new float[2];
    runOnMainSync(
        () -> {
          rotatedView.getLocationOnScreen(origin);
          point[0] = origin[0] + rotatedView.getWidth() * .85f;
          point[1] = origin[1] + rotatedView.getHeight() * .5f;
        });
    long down = SystemClock.uptimeMillis();
    pointer(down, MotionEvent.ACTION_DOWN, point[0], point[1]);
    pointer(down, MotionEvent.ACTION_UP, point[0], point[1]);
    await("4");
    colors(3, 3);
    close();
    launch();
    await("4");
    colors(3, 3);
    SpreadView reopened = surface();
    if (!reopened.fitsPage() || values(reopened)[0] != 1)
      throw new AssertionError("Reopened final page did not fit the screen");
    close();
  }

  private void colors(int left, int right) {
    SpreadView view = surface();
    int[] sampled = new int[2];
    runOnMainSync(
        () -> {
          android.graphics.Bitmap bitmap =
              android.graphics.Bitmap.createBitmap(
                  32, 32, android.graphics.Bitmap.Config.ARGB_8888);
          android.graphics.Canvas canvas = new android.graphics.Canvas(bitmap);
          canvas.scale(32f / view.getWidth(), 32f / view.getHeight());
          view.draw(canvas);
          // The 2:3 fixture pages are centered, with side margins on wide tablets.
          int halfPage =
              left == right
                  ? 0
                  : Math.min(8, Math.round(32f * view.getHeight() / (3 * view.getWidth())));
          sampled[0] = bitmap.getPixel(16 - halfPage, 16);
          sampled[1] = bitmap.getPixel(16 + halfPage, 16);
          bitmap.recycle();
        });
    if (sampled[0] != SpreadFixture.COLORS[left] || sampled[1] != SpreadFixture.COLORS[right])
      throw new AssertionError("Unexpected printed pages: " + java.util.Arrays.toString(sampled));
  }

  private void twoFingers(long down, int action, float[] touch, float scale) {
    MotionEvent.PointerProperties[] props = new MotionEvent.PointerProperties[2];
    MotionEvent.PointerCoords[] coords = new MotionEvent.PointerCoords[2];
    for (int i = 0; i < 2; i++) {
      props[i] = new MotionEvent.PointerProperties();
      props[i].id = i;
      props[i].toolType = MotionEvent.TOOL_TYPE_FINGER;
      coords[i] = new MotionEvent.PointerCoords();
      coords[i].x = touch[0] + (i == 0 ? -1 : 1) * touch[2] * scale;
      coords[i].y = touch[1];
      coords[i].pressure = coords[i].size = 1;
    }
    MotionEvent event =
        MotionEvent.obtain(
            down,
            SystemClock.uptimeMillis(),
            action,
            2,
            props,
            coords,
            0,
            0,
            1,
            1,
            0,
            0,
            InputDevice.SOURCE_TOUCHSCREEN,
            0);
    try {
      sendPointerSync(event);
    } finally {
      event.recycle();
    }
  }

  private void verifyDelayedTaps() {
    SpreadView view = surface();
    // Model hardware events held in the UI queue for longer than Android's
    // long-press timeout. Their own timestamps still describe two short taps.
    long now = SystemClock.uptimeMillis();
    long hold = android.view.ViewConfiguration.getLongPressTimeout();
    long down = now - hold - 250;
    timedSample(view, down, down, MotionEvent.ACTION_DOWN);
    SystemClock.sleep(45);
    timedSample(view, down, down + 20, MotionEvent.ACTION_UP);
    SystemClock.sleep(android.view.ViewConfiguration.getDoubleTapTimeout() + 150);
    timedSample(view, down + 90, down + 90, MotionEvent.ACTION_DOWN);
    timedSample(view, down + 90, down + 110, MotionEvent.ACTION_UP);
    awaitZoom(view, 2);
    await("1");
    colors(0, 0);
    runOnMainSync(() -> view.fit(false));
    down = SystemClock.uptimeMillis() - hold - 100;
    timedSample(view, down, down, MotionEvent.ACTION_DOWN);
    timedSample(view, down, down + hold + 40, MotionEvent.ACTION_UP);
    SystemClock.sleep(android.view.ViewConfiguration.getDoubleTapTimeout() + 50);
    await("1");
    if (values(view)[0] != 1) throw new AssertionError("A stationary hold changed zoom");
  }

  private void timedSample(SpreadView view, long down, long when, int action) {
    runOnMainSync(
        () -> {
          MotionEvent event =
              MotionEvent.obtain(
                  down, when, action, view.getWidth() * .63f, view.getHeight() * .48f, 0);
          event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
          try {
            view.dispatchTouchEvent(event);
          } finally {
            event.recycle();
          }
        });
  }

  private void awaitZoom(SpreadView view, float wanted) {
    long end = SystemClock.uptimeMillis() + 10000;
    while (SystemClock.uptimeMillis() < end) {
      if (Math.abs(values(view)[0] - wanted) < .01f) return;
      SystemClock.sleep(10);
    }
    throw new AssertionError("Double tap did not zoom");
  }

  private void pointer(long down, int action, float x, float y) {
    MotionEvent event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, x, y, 0);
    event.setSource(android.view.InputDevice.SOURCE_TOUCHSCREEN);
    try {
      sendPointerSync(event);
    } finally {
      event.recycle();
    }
  }

  private void queuePointer(long down, long when, int action, float x, float y) {
    MotionEvent event = MotionEvent.obtain(down, when, action, x, y, 0);
    event.setSource(InputDevice.SOURCE_TOUCHSCREEN);
    try {
      if (!getUiAutomation().injectInputEvent(event, false))
        throw new AssertionError("Android rejected touch input");
    } finally {
      event.recycle();
    }
  }

  private float[] values(SpreadView view) {
    float[] result = new float[3];
    runOnMainSync(
        () -> {
          result[0] = view.zoom();
          result[1] = view.x();
          result[2] = view.y();
        });
    return result;
  }

  @Override
  public void callActivityOnResume(Activity resumed) {
    super.callActivityOnResume(resumed);
    // Android can recreate a tablet activity during a configuration change.
    if (resumed instanceof FixedActivity) activity = (FixedActivity) resumed;
  }

  private SpreadView attachedSurface() {
    for (View v : views()) {
      if (v instanceof SpreadView && v.isAttachedToWindow()) return (SpreadView) v;
    }
    return null;
  }

  private SpreadView surface() {
    AtomicReference<SpreadView> found = new AtomicReference<>();
    runOnMainSync(() -> found.set(attachedSurface()));
    if (found.get() == null) throw new AssertionError("Missing reading surface");
    return found.get();
  }

  private void launch() {
    Intent intent =
        new Intent(getTargetContext(), FixedActivity.class)
            .setData(uri)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
    activity = (FixedActivity) startActivitySync(intent);
    if ("endurance".equals(args.getString("mode")) || "gestures".equals(args.getString("mode"))) {
      // Automated page turns do not count as physical input for screen sleep.
      runOnMainSync(
          () -> activity.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON));
    }
  }

  private void close() {
    runOnMainSync(() -> activity.finish());
    long timeout = SystemClock.uptimeMillis() + 10000;
    AtomicBoolean closed = new AtomicBoolean();
    do {
      runOnMainSync(() -> closed.set(activity.isDestroyed()));
      if (closed.get()) return;
      SystemClock.sleep(10);
    } while (SystemClock.uptimeMillis() < timeout);
    throw new AssertionError("Previous activity has not closed");
  }

  private void recordDraws(int trial, String operation, long start, int first, int end) {
    SpreadView view = surface();
    long[] drawn = new long[2];
    long deadline = SystemClock.uptimeMillis() + 120000;
    do {
      runOnMainSync(
          () -> {
            drawn[0] = view.drawNanos(first, end, false);
            drawn[1] = view.drawNanos(first, end, true);
          });
      if (drawn[0] >= start && drawn[1] >= drawn[0]) {
        recordAt(trial, operation, start, drawn[0]);
        recordAt(trial, operation + "_final", start, drawn[1]);
        return;
      }
      SystemClock.sleep(5);
    } while (SystemClock.uptimeMillis() < deadline);
    throw new AssertionError(
        "Timed out waiting for "
            + operation
            + " to draw pages "
            + (first + 1)
            + "–"
            + end
            + " at final resolution");
  }

  private void record(int trial, String operation, long start) {
    recordAt(trial, operation, start, System.nanoTime());
  }

  private void recordAt(int trial, String operation, long start, long timestamp) {
    rows.append(
        String.format(Locale.ROOT, "%d,%s,%.3f\n", trial, operation, (timestamp - start) / 1e6));
  }

  private ArrayList<View> views() {
    ArrayList<View> list = new ArrayList<>();
    list.add(activity.getWindow().getDecorView());
    for (int i = 0; i < list.size(); i++)
      if (list.get(i) instanceof ViewGroup) {
        ViewGroup group = (ViewGroup) list.get(i);
        for (int j = 0; j < group.getChildCount(); j++) list.add(group.getChildAt(j));
      }
    return list;
  }

  private void click(String description) {
    runOnMainSync(
        () -> {
          for (View v : views())
            if (v instanceof Button
                && v.isShown()
                && v.isEnabled()
                && description.equals(v.getContentDescription())) {
              v.performClick();
              return;
            }
          throw new AssertionError("Missing visible, enabled button: " + description);
        });
  }

  private void await(String pages) {
    long timeout =
        SystemClock.uptimeMillis() + ("late".equals(args.getString("mode")) ? 120000 : 30000);
    while (SystemClock.uptimeMillis() < timeout) {
      AtomicBoolean ok = new AtomicBoolean();
      runOnMainSync(
          () -> {
            for (View v : views()) {
              CharSequence desc = v.getContentDescription();
              if (desc != null && desc.toString().startsWith("Page " + pages + " of "))
                ok.set(true);
            }
          });
      if (ok.get()) return;
      SystemClock.sleep(5);
    }
    StringBuilder actual = new StringBuilder();
    runOnMainSync(
        () -> {
          for (View v : views())
            if (v instanceof TextView) actual.append(((TextView) v).getText()).append(" ");
        });
    throw new AssertionError("Timed out waiting for " + pages + ". Visible controls: " + actual);
  }
}
