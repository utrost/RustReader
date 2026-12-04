package org.rustreader.app;

import android.graphics.*;
import android.text.*;
import android.text.style.ReplacementSpan;

// Image rows exist only in the layout. Persistent positions and selections
// remain in the original chapter's UTF-16 coordinates.
final class InlineFigures {
  private final int[] offsets;
  private final int[] slots;
  private final int first;
  private int width, height;
  private final android.util.SparseArray<Bitmap> visible = new android.util.SparseArray<>();
  private final String[] captions;

  InlineFigures(int[] offsets, int first, String[] captions) {
    this.offsets = offsets;
    this.first = first;
    this.captions = captions;
    slots = new int[offsets.length];
    for (int i = 0; i < slots.length; i++) slots[i] = offsets[i] + 3 * i;
  }

  int before(int source) {
    return source + 3 * lower(offsets, source);
  }

  int after(int source) {
    return source + 3 * lower(offsets, source + 1);
  }

  int source(int at) {
    int i = lower(slots, at - 2);
    return i < slots.length && slots[i] <= at ? offsets[i] : at - 3 * i;
  }

  int figureAt(int at) {
    int i = lower(slots, at - 2);
    return i < slots.length && slots[i] <= at ? first + i : -1;
  }

  int marker(int global) {
    return slots[global - first] + 1;
  }

  private static int lower(int[] arr, int key) {
    int l = 0, r = arr.length;
    while (l < r) {
      int m = (l + r) >>> 1;
      if (arr[m] < key) l = m + 1;
      else r = m;
    }
    return l;
  }

  Spanned layout(Spanned original) {
    if (slots.length == 0) return original;
    StringBuilder body = new StringBuilder();
    int pos = 0;
    for (int at : offsets) {
      body.append(original, pos, at).append("\n\uFFFC\n");
      pos = at;
    }
    body.append(original, pos, original.length());
    SpannableString page = new SpannableString(body);
    for (Object span : original.getSpans(0, original.length(), Object.class)) {
      int a = after(original.getSpanStart(span)), b = before(original.getSpanEnd(span));
      if (a < b) page.setSpan(span, a, b, original.getSpanFlags(span));
    }
    for (int i = 0; i < slots.length; i++) {
      int at = slots[i] + 1;
      page.setSpan(new Picture(first + i), at, at + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
    }
    return page;
  }

  void size(int w, int h) {
    width = w;
    height = Math.max(1, Math.min((int) (h * .32f), (int) (w * .60f)));
  }

  void visible(int from, int to, ReadingPage.Listener listener) {
    int start = lower(slots, from - 1) + first, end = lower(slots, to - 1) + first;
    for (int i = visible.size() - 1; i >= 0; i--)
      if (visible.keyAt(i) < start || visible.keyAt(i) >= end) visible.removeAt(i);
    for (int i = start; i < end; i++)
      if (visible.indexOfKey(i) < 0) {
        visible.put(i, null);
        listener.inlineIllustration(i);
      }
  }

  void result(int index, Bitmap bitmap) {
    if (visible.indexOfKey(index) >= 0) visible.put(index, bitmap);
  }

  void actions(android.app.Activity activity, int start, int end, PageActions actions) {
    for (int i = lower(slots, start - 1); i < lower(slots, end - 1); i++) {
      int at = slots[i] + 1;
      actions.add(
          "Illustration " + (first + i + 1) + " · " + captions[first + i],
          () -> {
            if (!enlarge(activity, at))
              android.widget.Toast.makeText(
                      activity, "Illustration unavailable", android.widget.Toast.LENGTH_SHORT)
                  .show();
          });
    }
  }

  boolean enlarge(android.content.Context context, int at) {
    int index = figureAt(at);
    Bitmap bitmap = visible.get(index);
    if (bitmap == null) return false;
    android.widget.ImageView picture = new android.widget.ImageView(context);
    picture.setScaleType(android.widget.ImageView.ScaleType.FIT_CENTER);
    picture.setAdjustViewBounds(true);
    picture.setMinimumHeight(context.getResources().getDisplayMetrics().heightPixels / 2);
    picture.setImageBitmap(bitmap);
    new android.app.AlertDialog.Builder(context)
        .setTitle(captions[index])
        .setView(picture)
        .setPositiveButton("Back to passage", null)
        .show();
    return true;
  }

  private final class Picture extends ReplacementSpan {
    final int index;

    Picture(int i) {
      index = i;
    }

    @Override
    public int getSize(
        Paint paint, CharSequence text, int start, int end, Paint.FontMetricsInt fm) {
      if (fm != null) {
        fm.top = fm.ascent = -height;
        fm.bottom = fm.descent = 0;
      }
      return width;
    }

    @Override
    public void draw(
        Canvas canvas,
        CharSequence text,
        int start,
        int end,
        float x,
        int top,
        int y,
        int bottom,
        Paint paint) {
      Bitmap b = visible.get(index);
      if (b == null) {
        canvas.drawText(captions[index], x, y - height * .45f, paint);
        return;
      }
      float scale = Math.min((float) width / b.getWidth(), (float) height / b.getHeight());
      float w = b.getWidth() * scale,
          h = b.getHeight() * scale,
          left = x + (width - w) / 2,
          t = y - height + (height - h) / 2;
      canvas.drawBitmap(b, null, new RectF(left, t, left + w, t + h), null);
    }
  }
}
