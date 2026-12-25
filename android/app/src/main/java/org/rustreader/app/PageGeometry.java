package org.rustreader.app;

import android.graphics.RectF;

/** Conversions between the visible cropped sheet, original page and screen. */
final class PageGeometry {
  static void fullBounds(RectF sheet, float[] crop) {
    if (crop == null) return;
    float w = sheet.width() / (crop[2] - crop[0]), h = sheet.height() / (crop[3] - crop[1]);
    float left = sheet.left - crop[0] * w, top = sheet.top - crop[1] * h;
    sheet.set(left, top, left + w, top + h);
  }

  static float normalized(float screen, float origin, float extent) {
    return Math.max(0, Math.min(1, (screen - origin) / extent));
  }

  static float screen(float normalized, float origin, float extent) {
    return origin + normalized * extent;
  }
}
