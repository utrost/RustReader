package org.rustreader.app;

import android.app.Activity;
import android.app.Instrumentation;
import android.content.Intent;
import android.graphics.RectF;
import android.os.Bundle;
import android.os.SystemClock;
import android.view.KeyEvent;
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
    try {
      activity =
          (ReaderActivity)
              startActivitySync(
                  new Intent(getTargetContext(), ReaderActivity.class)
                      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
      // Use the reader's Open action and rotate while the system picker owns focus.
      runOnMainSync(() -> activity.startActivityForResult(DocumentAccess.picker(), 1));
      awaitWindow(false);
      getUiAutomation().setRotation(android.app.UiAutomation.ROTATION_FREEZE_90);
      sendKeyDownUpSync(KeyEvent.KEYCODE_BACK);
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
      result.putString(
          "verified",
          "Picker cancellation across rotation, both conflict choices, Unicode passage offsets and"
              + " cropped page geometry");
      finish(Activity.RESULT_OK, result);
    } catch (Throwable error) {
      result.putString("error", android.util.Log.getStackTraceString(error));
      finish(Activity.RESULT_CANCELED, result);
    } finally {
      getUiAutomation().setRotation(android.app.UiAutomation.ROTATION_UNFREEZE);
      if (activity != null) runOnMainSync(activity::finish);
    }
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
