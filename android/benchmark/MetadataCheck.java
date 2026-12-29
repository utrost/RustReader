package org.rustreader.app;

import android.app.Instrumentation;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.os.SystemClock;
import android.view.accessibility.AccessibilityNodeInfo;
import java.io.File;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONArray;
import org.json.JSONObject;

/** Read the desktop regression fixtures through the installed app's native bridge and inspector. */
final class MetadataCheck {
  static void run(Instrumentation test, ReaderActivity activity) throws Exception {
    File directory =
        Files.createTempDirectory(activity.getCacheDir().toPath(), "metadata-check").toFile();
    ExecutorService worker = Executors.newSingleThreadExecutor();
    try {
      String library =
          new File(activity.getApplicationInfo().nativeLibraryDir, "libpdfium.so")
              .getAbsolutePath();
      for (String name : new String[] {"utf16.epub", "qualified.pdf", "utf16.cbr", "utf16.cbz"}) {
        File book = new File(directory, name);
        try (InputStream source = test.getContext().getAssets().open(name)) {
          Files.copy(source, book.toPath(), StandardCopyOption.REPLACE_EXISTING);
        }
        int format =
            name.endsWith("epub")
                ? Native.EPUB_METADATA
                : name.endsWith("pdf") ? Native.PDF_METADATA : Native.COMIC_METADATA;
        String expected =
            format == Native.EPUB_METADATA
                ? "Über den Fluß"
                : format == Native.PDF_METADATA ? "Accepted by Ada" : "Comic page marker";
        try (ParcelFileDescriptor fd = DocumentAccess.open(activity, Uri.fromFile(book))) {
          JSONArray rows = new JSONArray(Native.embeddedFields(fd.getFd(), format, library));
          boolean found = false;
          for (int i = 0; i < rows.length(); i++)
            if (rows.getJSONArray(i).getString(1).contains(expected)) found = true;
          if (!found) throw new AssertionError("Missing embedded field in " + name);
        }
        File output = new File(directory, "report.json");
        try (ParcelFileDescriptor fd = DocumentAccess.open(activity, Uri.fromFile(book))) {
          Native.writeMetadata(fd.getFd(), format, name, library, output.getAbsolutePath());
        }
        JSONObject report =
            new JSONObject(
                new String(
                    Files.readAllBytes(output.toPath()), java.nio.charset.StandardCharsets.UTF_8));
        if (report.getLong("size_bytes") != book.length()
            || !report.getJSONArray("occurrences").toString().contains(expected))
          throw new AssertionError("Incorrect exported metadata for " + name);
      }
      File comic = new File(directory, "utf16.cbz");
      test.runOnMainSync(
          () ->
              BookDetails.inspect(
                  activity, comic.getName(), Uri.fromFile(comic), Native.COMIC_METADATA, worker));
      long deadline = SystemClock.uptimeMillis() + 15000;
      boolean filtered = false;
      do {
        AccessibilityNodeInfo root = test.getUiAutomation().getRootInActiveWindow();
        if (root != null && !filtered) {
          AccessibilityNodeInfo search = findFilter(root);
          if (search != null) {
            android.os.Bundle args = new android.os.Bundle();
            args.putCharSequence(
                AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, "marker");
            filtered = search.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, args);
          }
        }
        if (filtered
            && root != null
            && !root.findAccessibilityNodeInfosByText("Comic page marker").isEmpty()) return;
        SystemClock.sleep(80);
      } while (SystemClock.uptimeMillis() < deadline);
      throw new AssertionError(
          filtered
              ? "ComicInfo page bookmark missing from Android inspector"
              : "Could not type in metadata filter");
    } finally {
      worker.shutdown();
      File[] files = directory.listFiles();
      if (files != null) for (File file : files) file.delete();
      directory.delete();
    }
  }

  private static AccessibilityNodeInfo findFilter(AccessibilityNodeInfo node) {
    if (node.isEditable()) return node;
    for (int i = 0; i < node.getChildCount(); i++) {
      AccessibilityNodeInfo child = node.getChild(i);
      if (child == null) continue;
      AccessibilityNodeInfo found = findFilter(child);
      if (found != null) return found;
    }
    return null;
  }
}
