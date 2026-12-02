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

// Instrumentation runs inside the target process so all page rendering and native decoding
// use the installed APK. The probe only operates on the dedicated benchmark document.
public final class TabletBenchmark extends Instrumentation {
  private Bundle args;
  private FixedActivity activity;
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
    try {
      String name = args.getString("file", "");
      if (!name.matches("benchmark\\.(pdf|cbz|cbr)"))
        throw new IllegalArgumentException("Use benchmark.pdf, benchmark.cbz or benchmark.cbr");
      File dir = getTargetContext().getExternalFilesDir(null);
      File file = new File(dir, name);
      if (!file.isFile()) throw new IllegalStateException("Stage the file at " + file);
      uri = Uri.fromFile(file);
      if ("endurance".equals(args.getString("mode"))) {
        endurance(result, dir);
        finish(Activity.RESULT_OK, result);
        return;
      }
      for (int trial = 1; trial <= 3; trial++) {
        reset();
        trial(trial);
      }
      result.putString("timings", rows.toString());
      finish(Activity.RESULT_OK, result);
    } catch (Throwable t) {
      result.putString("error", android.util.Log.getStackTraceString(t));
      finish(Activity.RESULT_CANCELED, result);
    }
  }

  private void reset() {
    SharedPreferences.Editor legacy = getTargetContext().getSharedPreferences("reader", 0).edit();
    for (String key : new String[] {"page", "spread", "fitPage", "x", "y", "zoom"})
      legacy.remove(uri + "#" + key);
    legacy.commit();
    SharedPreferences.Editor reset = Positions.book(getTargetContext(), uri.toString()).edit();
    for (String key : new String[] {"page", "spread", "fitPage", "x", "y", "zoom"})
      reset.remove(key);
    reset.commit();
  }

  private void trial(int trial) {
    long start = System.nanoTime();
    launch();
    await("1");
    record(trial, "open", start);
    start = System.nanoTime();
    runOnMainSync(() -> activity.goToPage(20));
    await("20");
    record(trial, "to20", start);
    start = System.nanoTime();
    click("Two pages");
    await("20–21");
    record(trial, "spread", start);
    start = System.nanoTime();
    click("›");
    await("22–23");
    record(trial, "turn_spread", start);
    close();
    start = System.nanoTime();
    launch();
    await("22–23");
    record(trial, "resume", start);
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

  // Exercise the same touch dispatcher used by a reader who double-taps a
  // detail, pans over it, closes the file and reopens the saved spread.
  private void checkZoomResume(int trial) {
    launch();
    await("22–23");
    SpreadView surface = surface();
    float[] location = new float[3];
    runOnMainSync(
        () -> {
          int[] origin = new int[2];
          surface.getLocationOnScreen(origin);
          location[0] = origin[0] + surface.getWidth() * .63f;
          location[1] = origin[1] + surface.getHeight() * .48f;
          location[2] = surface.getWidth() * .16f;
        });
    long start = System.nanoTime();
    for (int i = 0; i < 2; i++) {
      long down = SystemClock.uptimeMillis();
      pointer(down, MotionEvent.ACTION_DOWN, location[0], location[1]);
      pointer(down, MotionEvent.ACTION_UP, location[0], location[1]);
      SystemClock.sleep(55);
    }
    awaitZoom(surface, 2);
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
    for (int i = 0; i < before.length; i++)
      if (Math.abs(after[i] - before[i]) > .01f)
        throw new AssertionError("Lost zoom or pan on reopen");
    record(trial, "resume_zoom", start);
    close();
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

  private SpreadView surface() {
    java.util.concurrent.atomic.AtomicReference<SpreadView> found =
        new java.util.concurrent.atomic.AtomicReference<>();
    runOnMainSync(
        () -> {
          for (View v : views()) if (v instanceof SpreadView) found.set((SpreadView) v);
        });
    if (found.get() == null) throw new AssertionError("Missing reading surface");
    return found.get();
  }

  private void launch() {
    Intent intent =
        new Intent(getTargetContext(), FixedActivity.class)
            .setData(uri)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
    activity = (FixedActivity) startActivitySync(intent);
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

  private void record(int trial, String operation, long start) {
    rows.append(
        String.format(
            Locale.ROOT, "%d,%s,%.3f\n", trial, operation, (System.nanoTime() - start) / 1e6));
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

  private void click(String label) {
    runOnMainSync(
        () -> {
          for (View v : views())
            if (v instanceof Button && ((Button) v).getText().toString().equals(label)) {
              v.performClick();
              return;
            }
          throw new AssertionError("Missing " + label);
        });
  }

  private void await(String pages) {
    long timeout = SystemClock.uptimeMillis() + 30000;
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
