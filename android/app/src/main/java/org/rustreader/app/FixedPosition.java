package org.rustreader.app;

import android.content.SharedPreferences;

final class FixedPosition {
  final int count;
  private final SharedPreferences store;
  int page;
  boolean spread, fitPage;
  float zoom, x, y;

  FixedPosition(SharedPreferences store, int count) {
    this.store = store;
    this.count = count;
    page = Math.max(0, Math.min(count - 1, store.getInt("page", 0)));
    spread = store.getBoolean("spread", false);
    fitPage = store.getBoolean("fitPage", false);
    zoom = Math.max(1, Math.min(4, store.getFloat("zoom", 1)));
    x = store.getFloat("x", 0);
    y = store.getFloat("y", 0);
  }

  int start() {
    return !spread || page == 0 ? page : 1 + 2 * ((page - 1) / 2);
  }

  int end() {
    int first = start();
    return Math.min(count, first + (spread && first != 0 ? 2 : 1));
  }

  void resetPan() {
    x = 0;
    y = 0;
  }

  void save(SpreadView view) {
    fitPage = view.fitsPage();
    zoom = view.zoom();
    x = view.x();
    y = view.y();
    store
        .edit()
        .putInt("page", page)
        .putBoolean("spread", spread)
        .putBoolean("fitPage", fitPage)
        .putFloat("zoom", zoom)
        .putFloat("x", x)
        .putFloat("y", y)
        .apply();
  }
}
