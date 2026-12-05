package org.rustreader.app;

import android.content.SharedPreferences;

final class FixedPosition {
  final int count;
  private final SharedPreferences store;
  int page;
  boolean continuous, spread, fitPage, autoSpread, pairCover, rtl;
  boolean crop;
  float cropPadding;
  float zoom, x, y;

  FixedPosition(SharedPreferences store, int count) {
    this.store = store;
    this.count = count;
    page = Math.max(0, Math.min(count - 1, store.getInt("page", 0)));
    crop = store.getBoolean("crop", false);
    cropPadding = store.getFloat("cropPadding", 0);
    continuous = store.getBoolean("continuous", false);
    spread = store.getBoolean("spread", false);
    autoSpread = store.getBoolean("autoSpread", false);
    pairCover = store.getBoolean("pairCover", false);
    rtl = store.getBoolean("rtl", false);
    fitPage = store.getBoolean("fitPage", false);
    zoom = Math.max(1, Math.min(4, store.getFloat("zoom", 1)));
    x = store.getFloat("x", 0);
    y = store.getFloat("y", 0);
  }

  android.os.Bundle snapshot() {
    android.os.Bundle place = new android.os.Bundle();
    place.putInt("page", page);
    place.putBoolean("continuous", continuous);
    place.putBoolean("spread", spread);
    place.putBoolean("autoSpread", autoSpread);
    place.putBoolean("pairCover", pairCover);
    place.putBoolean("rtl", rtl);
    place.putBoolean("fitPage", fitPage);
    place.putBoolean("crop", crop);
    place.putFloat("cropPadding", cropPadding);
    place.putFloat("zoom", zoom);
    place.putFloat("x", x);
    place.putFloat("y", y);
    return place;
  }

  void restore(android.os.Bundle place) {
    page = Math.max(0, Math.min(count - 1, place.getInt("page")));
    continuous = place.getBoolean("continuous");
    spread = place.getBoolean("spread");
    autoSpread = place.getBoolean("autoSpread");
    pairCover = place.getBoolean("pairCover");
    rtl = place.getBoolean("rtl");
    fitPage = place.getBoolean("fitPage");
    crop = place.getBoolean("crop");
    cropPadding = place.getFloat("cropPadding");
    zoom = place.getFloat("zoom");
    x = place.getFloat("x");
    y = place.getFloat("y");
  }

  int start() {
    int firstPair = pairCover ? 0 : 1;
    return !spread || page < firstPair ? page : firstPair + 2 * ((page - firstPair) / 2);
  }

  int end() {
    int first = start();
    return Math.min(count, first + (spread && (pairCover || first != 0) ? 2 : 1));
  }

  int renderStart() {
    return continuous ? Math.max(0, page - 1) : start();
  }

  int renderEnd() {
    return continuous ? Math.min(count, page + 4) : end();
  }

  boolean orient(int width, int height) {
    if (continuous || !autoSpread || spread == (width > height)) return false;
    spread = width > height;
    resetPan();
    return true;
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
        .putBoolean("crop", crop)
        .putFloat("cropPadding", cropPadding)
        .putInt("page", page)
        .putBoolean("continuous", continuous)
        .putBoolean("spread", spread)
        .putBoolean("autoSpread", autoSpread)
        .putBoolean("pairCover", pairCover)
        .putBoolean("rtl", rtl)
        .putBoolean("fitPage", fitPage)
        .putFloat("zoom", zoom)
        .putFloat("x", x)
        .putFloat("y", y)
        .apply();
  }
}
