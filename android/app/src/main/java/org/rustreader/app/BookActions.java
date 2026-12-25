package org.rustreader.app;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import java.util.Map;
import java.util.function.Supplier;

/** Routes system picker results for the current reader and owns pending Library picks. */
final class BookActions {
  private LibraryPlace pending;

  boolean finish(
      int request,
      int result,
      Intent data,
      Uri source,
      Dictionary dictionary,
      CloudBrowser cloud,
      FileExport export) {
    boolean ok = result == Activity.RESULT_OK;
    switch (request) {
      case LibraryPlace.IMPORT:
      case LibraryPlace.EXPORT:
        LibraryPlace place = pending;
        pending = null;
        if (place != null && ok && data != null && place.source.equals(source))
          place.finish(request == LibraryPlace.IMPORT, data.getData());
        return true;
      case Dictionary.PICK:
        if (ok) dictionary.picked(data);
        return true;
      case CloudBrowser.EDITED_BOOK:
        cloud.editedBook(ok ? data : null);
        return true;
      case CloudBrowser.TREE:
        if (ok) cloud.destination(data);
        return true;
      case FileExport.REQUEST:
        export.finish(ok && data != null ? data.getData() : null, source);
        return true;
      default:
        return false;
    }
  }

  void libraryMenu(
      Map<String, Runnable> items,
      Activity activity,
      String identity,
      Supplier<LibraryPlace> place,
      CloudBrowser cloud) {
    items.put("Forget Library pairing…", () -> LibraryPlace.forget(activity, identity));
    if (activity.getSharedPreferences("library-place-v1", 0).contains("unsent:" + identity))
      items.put("Restore last unsent place", () -> place.get().restoreUnsent());
    items.put("Pull synced Library place", () -> place.get().sync(cloud, true));
    items.put("Publish current Library place", () -> place.get().sync(cloud, false));
    items.put("Import Library reading place…", () -> pick(place.get(), true));
    items.put("Export Library reading place…", () -> pick(place.get(), false));
  }

  private void pick(LibraryPlace place, boolean load) {
    pending = place;
    place.pick(load);
  }
}
