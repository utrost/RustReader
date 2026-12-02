package org.rustreader.app;

import android.content.Context;
import android.graphics.*;
import android.view.*;

final class SpreadView extends View {
  private final Paint paint = new Paint(Paint.FILTER_BITMAP_FLAG);
  private final ScaleGestureDetector pinch;
  private final GestureDetector gestures;
  private Bitmap[] pages = {};
  private float zoom = 1, scrollX = 0, scrollY = 0;
  private boolean pinching;

  interface Listener {
    void turn(boolean forward);

    void moved();
  }

  private final Listener listener;

  SpreadView(Context context, Listener listener) {
    super(context);
    this.listener = listener;
    setBackgroundColor(0xffdeded8);
    pinch =
        new ScaleGestureDetector(
            context,
            new ScaleGestureDetector.SimpleOnScaleGestureListener() {
              @Override
              public boolean onScale(ScaleGestureDetector d) {
                float old = zoom;
                zoom = Math.max(1, Math.min(4, zoom * d.getScaleFactor()));
                scrollX = (scrollX + d.getFocusX()) * zoom / old - d.getFocusX();
                scrollY = (scrollY + d.getFocusY()) * zoom / old - d.getFocusY();
                clamp();
                invalidate();
                return true;
              }
            });
    gestures =
        new GestureDetector(
            context,
            new GestureDetector.SimpleOnGestureListener() {
              @Override
              public boolean onDown(MotionEvent e) {
                return true;
              }

              @Override
              public boolean onScroll(MotionEvent a, MotionEvent b, float dx, float dy) {
                if (!pinching) {
                  scrollX += dx;
                  scrollY += dy;
                  clamp();
                  invalidate();
                }
                return true;
              }

              @Override
              public boolean onSingleTapConfirmed(MotionEvent e) {
                if (!pinching) listener.turn(e.getX() >= getWidth() / 2f);
                return true;
              }

              @Override
              public boolean onDoubleTap(MotionEvent e) {
                setZoom(zoom == 1 ? 2 : 1);
                return true;
              }
            });
  }

  float zoom() {
    return zoom;
  }

  float x() {
    return scrollX / Math.max(1, getWidth());
  }

  float y() {
    return scrollY / Math.max(1, getWidth());
  }

  void show(Bitmap[] images, float level, float x, float y) {
    pages = images;
    zoom = level;
    scrollX = x * getWidth();
    scrollY = y * getWidth();
    clamp();
    invalidate();
  }

  void setZoom(float level) {
    zoom = level;
    scrollX = scrollY = 0;
    clamp();
    invalidate();
    listener.moved();
  }

  void fit() {
    setZoom(1);
  }

  private float scale() {
    int width = 0;
    for (Bitmap image : pages) width += image.getWidth();
    return getWidth() * zoom / Math.max(1, width);
  }

  private void clamp() {
    int tallest = 0;
    for (Bitmap image : pages) tallest = Math.max(tallest, image.getHeight());
    scrollX = Math.max(0, Math.min(scrollX, getWidth() * (zoom - 1)));
    scrollY = Math.max(0, Math.min(scrollY, tallest * scale() - getHeight()));
  }

  @Override
  protected void onSizeChanged(int w, int h, int oldW, int oldH) {
    if (oldW > 0) {
      scrollX *= w / (float) oldW;
      scrollY *= w / (float) oldW;
    }
    clamp();
  }

  @Override
  protected void onDraw(Canvas canvas) {
    float factor = scale(), left = -scrollX;
    for (Bitmap image : pages) {
      float right = left + image.getWidth() * factor;
      canvas.drawBitmap(
          image,
          null,
          new RectF(left, -scrollY, right, image.getHeight() * factor - scrollY),
          paint);
      left = right;
    }
  }

  @Override
  public boolean onTouchEvent(MotionEvent e) {
    if (e.getActionMasked() == MotionEvent.ACTION_DOWN) pinching = false;
    if (e.getPointerCount() > 1) pinching = true;
    pinch.onTouchEvent(e);
    gestures.onTouchEvent(e);
    if (e.getActionMasked() == MotionEvent.ACTION_UP) listener.moved();
    return true;
  }
}
