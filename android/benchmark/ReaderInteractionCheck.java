package org.rustreader.app;

import android.accessibilityservice.AccessibilityService;
import android.app.Activity;
import android.app.Instrumentation;
import android.content.Intent;
import android.graphics.RectF;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.accessibility.AccessibilityNodeInfo;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.JSONObject;

/** Exercises the installed APK with a system picker and the Library conflict choice. */
public final class ReaderInteractionCheck extends Instrumentation {
  private ReaderActivity activity;

  @Override
  public void onCreate(Bundle args) {
    super.onCreate(args);
    start();
  }

  @Override
  public void onStart() {
    Bundle result = new Bundle();
    int code = Activity.RESULT_CANCELED;
    try {
      activity =
          (ReaderActivity)
              startActivitySync(
                  new Intent(getTargetContext(), ReaderActivity.class)
                      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK));
      // Use the reader's Open action and rotate while the system picker owns focus.
      awaitWindow(true);
      runOnMainSync(activity::openBook);
      awaitWindow(false);
      getUiAutomation().setRotation(android.app.UiAutomation.ROTATION_FREEZE_90);
      awaitWindow(false);
      getUiAutomation().waitForIdle(600, 8000);
      check(
          getUiAutomation().performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK),
          "System picker could not handle Back");
      awaitWindow(true);
      check(!activity.isFinishing(), "Cancelling the picker closed the reader");
      JSONObject local = new JSONObject("{\"kind\":\"page\",\"page\":2}");
      JSONObject baseline = new JSONObject("{\"page\":1,\"kind\":\"page\"}");
      JSONObject incoming = new JSONObject("{\"page\":3,\"kind\":\"page\"}");
      check(
          Native.passageConflict(local.toString(), baseline.toString(), incoming.toString()),
          "Missed conflict");
      check(
          !Native.passageConflict(
              local.toString(), "{\"page\":2,\"kind\":\"page\"}", incoming.toString()),
          "Key order caused a conflict");
      AtomicBoolean applied = new AtomicBoolean();
      for (boolean accept : new boolean[] {false, true}) {
        runOnMainSync(
            () -> LibraryPlace.choosePlace(activity, local, incoming, () -> applied.set(true)));
        press(accept ? "Use Library place" : "Stay here");
        waitForIdleSync();
        check(applied.get() == accept, "Incorrect conflict choice");
      }
      android.content.SharedPreferences prefs =
          activity.getSharedPreferences("library-place-v1", 0);
      String key = "test-" + java.util.UUID.randomUUID();
      String original = new JSONObject().put("binding", key).toString();
      prefs.edit().putString(key, original).putString("generation:" + key, "previous").commit();
      LibraryPlace.clearPairing(activity, key);
      check(
          !LibraryPlace.updatePairing(
              prefs, key, original, prefs.edit().putString("generation:" + key, "late")),
          "Forgotten pairing was restored");
      check(!prefs.contains("generation:" + key), "Forgotten generation was retained");
      String chapter = "🌱 Müller am Fluss";
      check(Native.passageOffset(chapter, "Müller") == 3, "Incorrect UTF-16 position");
      check(Native.passageQuote(chapter, 3).equals("Müller am Fluss"), "Incorrect excerpt");
      try {
        Native.passageOffset("A  B", "A  B");
        throw new AssertionError("Accepted noncanonical quote");
      } catch (java.io.IOException expected) {
      }
      for (float x : new float[] {-400, 20, 800}) {
        RectF sheet = new RectF(x, 20, x + 200, 320);
        PageGeometry.fullBounds(sheet, new float[] {.25f, .125f, .75f, .875f});
        check(
            PageGeometry.normalized(
                    PageGeometry.screen(.75f, sheet.left, sheet.width()), sheet.left, sheet.width())
                == .75f,
            "Selection coordinates changed");
      }
      MetadataCheck.run(this, activity);
      press("Close");
      result.putString(
          "verified",
          "Picker cancellation across rotation, both conflict choices, Unicode passage offsets and"
              + " cropped page geometry, plus metadata inspection and export for EPUB, PDF, CBR and"
              + " CBZ");
      code = Activity.RESULT_OK;
    } catch (Throwable error) {
      result.putString("error", android.util.Log.getStackTraceString(error));

    } finally {
      getUiAutomation().setRotation(android.app.UiAutomation.ROTATION_UNFREEZE);
      if (activity != null) runOnMainSync(activity::finish);
    }
    finish(code, result);
  }

  private void awaitWindow(boolean reader) {
    long deadline = SystemClock.uptimeMillis() + 12000;
    do {
      AccessibilityNodeInfo root = getUiAutomation().getRootInActiveWindow();
      if (root != null) {
        String owner = String.valueOf(root.getPackageName());
        if (reader
            ? owner.equals(getTargetContext().getPackageName())
            : owner.contains("documentsui")) return;
      }
      SystemClock.sleep(80);
    } while (SystemClock.uptimeMillis() < deadline);
    throw new AssertionError("Expected " + (reader ? "reader" : "system picker") + " window");
  }

  private void press(String label) {
    long deadline = SystemClock.uptimeMillis() + 8000;
    do {
      AccessibilityNodeInfo root = getUiAutomation().getRootInActiveWindow();
      if (root != null)
        for (AccessibilityNodeInfo node : root.findAccessibilityNodeInfosByText(label)) {
          if (label.equalsIgnoreCase(String.valueOf(node.getText()))
              && node.performAction(AccessibilityNodeInfo.ACTION_CLICK)) return;
        }
      SystemClock.sleep(60);
    } while (SystemClock.uptimeMillis() < deadline);
    throw new AssertionError("Missing dialog action " + label);
  }

  private static void check(boolean ok, String message) {
    if (!ok) throw new AssertionError(message);
  }
}
