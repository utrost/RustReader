package org.rustreader.app;

import android.app.AlertDialog;
import android.os.ParcelFileDescriptor;
import java.io.Closeable;
import java.io.File;
import java.io.IOException;
import java.util.concurrent.*;
import org.json.*;

// Text and outline access stays off the rendering worker. The secondary PDF
// session opens on the first request and owns its descriptor until close.
final class PdfTools implements Closeable {
  private final FixedActivity activity;
  private final PdfOcr ocr;
  private final BookSearch search;
  private final String identity;
  private final ParcelFileDescriptor fd;
  private final ExecutorService worker = Executors.newSingleThreadExecutor();
  private long handle;
  private volatile int generation;
  private volatile int navigation;
  private int visibleFirst, visibleLast;
  private final android.util.LruCache<Integer, JSONArray> pageInfo =
      new android.util.LruCache<>(12);
  private final java.util.Set<Integer> requested = new java.util.HashSet<>();

  PdfTools(FixedActivity activity, ParcelFileDescriptor fd, String identity) {
    this.identity = identity;
    this.activity = activity;
    search = new BookSearch(this::recognizeFromFind);
    ocr = new PdfOcr(activity, search::invalidate);
    this.fd = fd;
  }

  private long document() throws IOException {
    if (handle == 0) {
      File library = new File(activity.getApplicationInfo().nativeLibraryDir, "libpdfium.so");
      handle =
          Native.openPdf(
              fd.getFd(),
              library.getAbsolutePath(),
              activity.getIntent().getData().toString(),
              activity.getCacheDir().getAbsolutePath());
    }
    return handle;
  }

  private void post(int token, Runnable result) {
    activity.runOnUiThread(
        () -> {
          if (token == generation && !activity.isFinishing() && !activity.isDestroyed())
            result.run();
        });
  }

  void inspect(boolean contents, String file) {
    int token = ++generation;
    java.util.function.Consumer<JSONArray> details =
        contents
            ? null
            : BookDetails.show(
                activity,
                file,
                new JSONArray(),
                "Reading PDF metadata…",
                activity::saveMetadata,
                activity::editMetadata,
                activity::inspectEmbeddedFields);
    worker.execute(
        () -> {
          try {
            JSONArray fields = new JSONArray(Native.pdfInfo(document(), contents));
            post(
                token,
                () -> {
                  AlertDialog.Builder dialog = new AlertDialog.Builder(activity);
                  if (contents) {
                    dialog.setTitle("Contents");
                    String[] titles = new String[fields.length()];
                    for (int i = 0; i < titles.length; i++)
                      titles[i] = fields.optJSONArray(i).optString(1);
                    if (titles.length == 0) dialog.setMessage("This PDF has no bookmarks.");
                    else
                      dialog.setItems(
                          titles,
                          (d, i) -> activity.goToPage(fields.optJSONArray(i).optInt(0) + 1));
                  } else {
                    activity.metadataReady(fields);
                    details.accept(fields);
                    return;
                  }
                  dialog.setNegativeButton("Close", null).show();
                });
          } catch (Exception e) {
            post(
                token,
                () -> {
                  if (details != null) details.accept(new JSONArray());
                  message(e);
                });
          }
        });
  }

  void actions(int page) {
    int token = ++generation, visit = navigation;
    worker.execute(
        () -> {
          try {
            String text = Native.pdfText(document(), page);
            JSONArray links = new JSONArray(Native.pdfPageInfo(document(), page)).getJSONArray(1);
            post(
                token,
                () -> {
                  if (visit != navigation) return;
                  PageActions actions = new PageActions(activity);
                  actions.text(
                      text,
                      (choice, a, b, quote) -> {
                        if (choice == PageActions.Action.FIND) {
                          findSelection(quote);
                          return;
                        }
                        if (choice == PageActions.Action.COPY
                            || choice == PageActions.Action.LINKED_NOTE) {
                          activity.applySelection(page, choice, quote, null);
                          return;
                        }
                        worker.execute(
                            () -> {
                              try {
                                float[] boxes = Native.pdfMatch(document(), page, a, b);
                                JSONArray bounds = new JSONArray();
                                for (int i = 0; i < boxes.length; i += 4)
                                  bounds.put(
                                      new JSONArray()
                                          .put(boxes[i])
                                          .put(boxes[i + 1])
                                          .put(boxes[i + 2])
                                          .put(boxes[i + 3]));
                                post(
                                    token,
                                    () -> {
                                      if (visit == navigation)
                                        activity.applySelection(page, choice, quote, bounds);
                                    });
                              } catch (Exception e) {
                                post(token, () -> message(e));
                              }
                            });
                      });
                  for (int i = 0; i < links.length(); i++) {
                    JSONArray box = links.optJSONArray(i);
                    if (box == null) continue;
                    float[] point = {
                      (float) (box.optDouble(0) + box.optDouble(2)) / 2,
                      (float) (box.optDouble(1) + box.optDouble(3)) / 2
                    };
                    actions.add("Follow link " + (i + 1), () -> link(page, point, () -> {}));
                  }
                  actions.show("Page " + (page + 1) + " actions");
                });
          } catch (Exception e) {
            post(token, () -> message(e));
          }
        });
  }

  void range(int first, int count, String filename, FileExport export) {
    withDocument(id -> export.range(filename, id, true, first, count, activity.readerWindow()));
  }

  private void recognizeFromFind(int first, int last, int count, boolean includeEmbedded) {
    withDocument(id -> ocr.show(id, first, last, count, true, includeEmbedded));
  }

  private void withDocument(java.util.function.LongConsumer ready) {
    int token = generation;
    worker.execute(
        () -> {
          try {
            long id = document();
            post(token, () -> ready.accept(id));
          } catch (IOException e) {
            post(token, () -> message(e));
          }
        });
  }

  void findSelection(String quote) {
    if (search.seed(activity, quote)) activity.findText();
  }

  void find(int count, int pageAtStart, int direction, String filename) {
    int token = ++generation, openedAt = navigation;
    search.open(
        activity,
        worker,
        filename,
        identity,
        "Page",
        count,
        pageAtStart,
        () -> token == generation && openedAt == navigation,
        true,
        this::document,
        (page, start, end, nextEnd) -> {
          activity.goToPage(page + 1);
          int visit = navigation;
          worker.execute(
              () -> {
                try {
                  float[] bounds = Native.pdfMatch(document(), page, start, end);
                  float[] next =
                      nextEnd > 0
                          ? Native.pdfMatch(document(), page + 1, 0, nextEnd)
                          : new float[0];
                  post(
                      token,
                      () -> {
                        if (visit == navigation) activity.highlight(page, bounds, next);
                      });
                } catch (IOException ignored) {
                  // Extracted text may have no corresponding visible glyphs.
                }
              });
        },
        activity.matchNavigation,
        direction);
  }

  String label(int page) {
    JSONArray info = pageInfo.get(page);
    return info == null ? "" : info.optString(0);
  }

  void visible(int first, int last) {
    visibleFirst = first;
    visibleLast = last;
    int visit = navigation;
    for (int i = first; i < last; i++) {
      final int page = i;
      if (pageInfo.get(page) != null || !requested.add(page)) continue;
      worker.execute(
          () -> {
            JSONArray info = null;
            try {
              if (navigation == visit) info = new JSONArray(Native.pdfPageInfo(document(), page));
            } catch (IOException | JSONException ignored) {
              info = new JSONArray();
            }
            final JSONArray result = info;
            activity.runOnUiThread(
                () -> {
                  requested.remove(page);
                  if (!activity.isDestroyed() && !activity.isFinishing()) {
                    if (result != null) {
                      pageInfo.put(page, result);
                      activity.updatePageLabel();
                    } else if (page >= visibleFirst && page < visibleLast) {
                      visible(visibleFirst, visibleLast);
                    }
                  }
                });
          });
    }
  }

  void pageNumber(String text) {
    int visit = navigation, token = ++generation;
    worker.execute(
        () -> {
          try {
            int page = Native.pdfPageNumber(document(), text);
            post(
                token,
                () -> {
                  if (visit == navigation) activity.goToPage(page + 1);
                });
          } catch (IOException e) {
            post(
                token,
                () ->
                    android.widget.Toast.makeText(
                            activity, e.getMessage(), android.widget.Toast.LENGTH_LONG)
                        .show());
          }
        });
  }

  void link(int page, float[] point, Runnable miss) {
    JSONArray info = pageInfo.get(page);
    if (info != null && info.optJSONArray(1) != null) {
      JSONArray rects = info.optJSONArray(1);
      boolean hit = false;
      for (int i = 0; i < rects.length(); i++) {
        JSONArray rect = rects.optJSONArray(i);
        if (rect != null
            && point[0] >= rect.optDouble(0)
            && point[1] >= rect.optDouble(1)
            && point[0] <= rect.optDouble(2)
            && point[1] <= rect.optDouble(3)) {
          hit = true;
          break;
        }
      }
      if (!hit) {
        miss.run();
        return;
      }
    }
    int visit = navigation, token = ++generation;
    worker.execute(
        () -> {
          try {
            String value = Native.pdfLink(document(), page, point[0], point[1]);
            JSONArray target = "null".equals(value) ? null : new JSONArray(value);
            post(
                token,
                () -> {
                  if (visit != navigation) return;
                  if (target == null) miss.run();
                  else activity.followLink(target.optInt(0), target.optJSONArray(1));
                });
          } catch (IOException | JSONException e) {
            post(
                token,
                () -> {
                  if (visit == navigation) miss.run();
                });
          }
        });
  }

  void navigated() {
    navigation++;
  }

  void select(int page, float[] from, int last, float[] to) {
    int token = ++generation;
    int visit = navigation;
    worker.execute(
        () -> {
          try {
            String result =
                Native.pdfSelect(document(), page, from[0], from[1], last, to[0], to[1]);
            if ("null".equals(result)) {
              post(
                  token,
                  () -> {
                    if (visit != navigation) return;
                    new android.app.AlertDialog.Builder(activity)
                        .setTitle("No selectable text here")
                        .setMessage("Try another word, or recognize text in this page image.")
                        .setPositiveButton(
                            "Recognize page",
                            (d, w) ->
                                withDocument(
                                    id ->
                                        ocr.show(
                                            id, page, page, activity.pageCount(), false, true)))
                        .setNegativeButton("Cancel", null)
                        .show();
                  });
              return;
            }
            JSONArray selected = new JSONArray(result);
            int first = selected.getInt(0);
            String quote = selected.getString(1);
            JSONArray bounds = selected.getJSONArray(2), facing = selected.optJSONArray(3);
            post(
                token,
                () -> {
                  if (visit == navigation) activity.offerSelection(first, quote, bounds, facing);
                });
          } catch (Exception e) {
            post(token, () -> message(e));
          }
        });
  }

  void extract(int page, int count, String filename, FileExport export) {
    final int token = ++generation;
    worker.execute(
        () -> {
          try {
            long id = document();
            int[] sizes;
            try {
              sizes = Native.imageSizes(id, page);
            } catch (IOException unavailable) {
              sizes = new int[0];
              post(
                  token,
                  () ->
                      android.widget.Toast.makeText(
                              activity,
                              "Could not list embedded images. Page export is available.",
                              android.widget.Toast.LENGTH_LONG)
                          .show());
            }
            int source = Native.ocrSource(id, page);
            int afterImages = 2 + sizes.length / 2;
            String[] items = new String[afterImages + 3 + (source >= 0 ? 1 : 0)];
            items[0] = "Save page text";
            items[1] = "Save page as PNG";
            for (int i = 2; i < afterImages; i++) {
              items[i] =
                  "Save image "
                      + (i - 1)
                      + " · "
                      + sizes[(i - 2) * 2]
                      + " × "
                      + sizes[(i - 2) * 2 + 1];
            }
            if (source >= 0)
              items[afterImages] =
                  source == 1
                      ? "Use embedded text for this page"
                      : "Use recognized text for this page";
            items[items.length - 3] = "Recognize scanned pages…";
            items[items.length - 2] = "Select rectangular region…";
            items[items.length - 1] = export.rangeAction(true);
            post(
                token,
                () ->
                    new AlertDialog.Builder(activity)
                        .setTitle("Extract from page " + (page + 1))
                        .setItems(
                            items,
                            (d, i) -> {
                              if (source >= 0 && i == afterImages) {
                                worker.execute(
                                    () -> {
                                      try {
                                        Native.setOcrSource(id, page, source == 0);
                                        post(
                                            token,
                                            () -> {
                                              search.invalidate();
                                              activity.clearTextMatch();
                                            });
                                      } catch (IOException e) {
                                        post(token, () -> message(e));
                                      }
                                    });
                                return;
                              }
                              if (i == items.length - 3) {
                                ocr.show(id, page, page, count, false, false);
                                return;
                              }
                              if (i == items.length - 2) {
                                activity.selectRegion(page, new float[] {.1f, .1f, .9f, .9f});
                                return;
                              }
                              if (i == items.length - 1) {
                                export.range(
                                    filename, id, true, page, count, activity.readerWindow());
                                return;
                              }
                              String name =
                                  "Page " + (page + 1) + (i < 2 ? "" : " image " + (i - 1));
                              int item = i == 0 ? -1 : i == 1 ? -2 : i - 2;
                              export.extract(
                                  worker,
                                  FileExport.name(filename, name),
                                  file ->
                                      Native.extractFile(
                                          id, true, page, item, file.getAbsolutePath()));
                            })
                        .setNegativeButton("Cancel", null)
                        .show());
          } catch (IOException e) {
            post(token, () -> message(e));
          }
        });
  }

  void region(
      int page,
      float[] bounds,
      android.graphics.Bitmap image,
      String name,
      FileExport export,
      Runnable draw) {
    java.util.function.Consumer<float[]> pageSize =
        PdfRegion.show(
            activity,
            page,
            bounds,
            image,
            draw,
            (action, area, edge) -> {
              if (action == PdfRegion.Action.SAVE) {
                export.extract(
                    worker,
                    FileExport.name(name, "Page " + (page + 1) + " region"),
                    file ->
                        Native.pdfRegion(
                            document(),
                            page,
                            area[0],
                            area[1],
                            area[2],
                            area[3],
                            edge,
                            file.getAbsolutePath()));
                return;
              }
              final int token = generation;
              worker.execute(
                  () -> {
                    try {
                      if (action == PdfRegion.Action.COPY_TEXT) {
                        String quote =
                            Native.pdfRegion(
                                document(), page, area[0], area[1], area[2], area[3], edge, "");
                        post(
                            token,
                            () ->
                                activity.applySelection(
                                    page, PageActions.Action.COPY, quote, null));
                      } else {
                        File png = ClipboardImage.create(activity);
                        try {
                          Native.pdfRegion(
                              document(),
                              page,
                              area[0],
                              area[1],
                              area[2],
                              area[3],
                              edge,
                              png.getAbsolutePath());
                        } catch (IOException e) {
                          png.delete();
                          throw e;
                        }
                        if (action == PdfRegion.Action.FIGURE) {
                          String below = "";
                          if (area[3] < 1)
                            try {
                              below =
                                  Native.pdfRegion(
                                      document(),
                                      page,
                                      area[0],
                                      area[3],
                                      area[2],
                                      Math.min(1, area[3] + .12f),
                                      edge,
                                      "");
                            } catch (IOException ignored) {
                            }
                          String caption = below;
                          String source = Native.pdfSource(document(), page, page, name);
                          post(token, () -> ClipboardImage.figure(activity, png, caption, source));
                          return;
                        }
                        post(
                            token,
                            () ->
                                ClipboardImage.copy(
                                    activity, png, "Page " + (page + 1) + " region"));
                      }
                    } catch (IOException e) {
                      post(token, () -> message(e));
                    }
                  });
            });
    int token = generation;
    worker.execute(
        () -> {
          try {
            float[] size = Native.pdfPageSize(document(), page);
            post(token, () -> pageSize.accept(size));
          } catch (IOException e) {
            post(token, () -> message(e));
          }
        });
  }

  void copySource(int page, int last, String filename, java.util.function.Consumer<String> copy) {
    int token = generation;
    worker.execute(
        () -> {
          try {
            String source = Native.pdfSource(document(), page, last, filename);
            activity.runOnUiThread(() -> copy.accept(source));
          } catch (IOException e) {
            post(token, () -> message(e));
          }
        });
  }

  void exportMetadata(java.util.function.Consumer<JSONArray> export) {
    int token = ++generation;
    worker.execute(
        () -> {
          try {
            JSONArray fields = new JSONArray(Native.pdfInfo(document(), false));
            post(token, () -> export.accept(fields));
          } catch (Exception e) {
            post(token, () -> message(e));
          }
        });
  }

  private void message(Exception e) {
    new AlertDialog.Builder(activity)
        .setTitle("PDF information unavailable")
        .setMessage(e.getMessage())
        .setPositiveButton("Close", null)
        .show();
  }

  @Override
  public void close() {
    ocr.close();
    ++generation;
    worker.execute(
        () -> {
          if (handle != 0) Native.close(handle);
          try {
            fd.close();
          } catch (IOException ignored) {
          }
        });
    worker.shutdown();
  }
}
