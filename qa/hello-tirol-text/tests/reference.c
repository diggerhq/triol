// Host oracle. No Tirol headers, objects, positions or rendered data.
#include <cairo-ft.h>
#include <hb-ft.h>
#include <hb-ot.h>
#include <stdio.h>

int main(int argc, char **argv) {
    FT_Library ft;
    FT_Face face;
    if (argc != 3 || FT_Init_FreeType(&ft) || FT_New_Face(ft, argv[1], 0, &face)) return 2;
    hb_face_t *hbface = hb_ft_face_create_referenced(face);
    hb_font_t *font = hb_font_create(hbface);
    hb_ot_font_set_funcs(font);
    hb_buffer_t *b = hb_buffer_create();
    hb_buffer_add_utf8(b, "Hello, Tirol", -1, 0, -1);
    hb_buffer_set_language(b, hb_language_from_string("en", -1));
    hb_buffer_guess_segment_properties(b);
    hb_shape(font, b, NULL, 0);
    unsigned count;
    hb_glyph_info_t *glyph = hb_buffer_get_glyph_infos(b, &count);
    hb_glyph_position_t *pos = hb_buffer_get_glyph_positions(b, NULL);
    if (count != 12) return 2;

    cairo_surface_t *image = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, 640, 160);
    cairo_t *cr = cairo_create(image);
    cairo_set_source_rgb(cr, 1, 1, 1);
    cairo_paint(cr);
    cairo_set_source_rgb(cr, 0, 0, 0);
    cairo_font_face_t *cf = cairo_ft_font_face_create_for_ft_face(face, FT_LOAD_NO_HINTING);
    cairo_set_font_face(cr, cf);
    cairo_set_font_size(cr, 48);
    cairo_font_options_t *opts = cairo_font_options_create();
    cairo_font_options_set_hint_style(opts, CAIRO_HINT_STYLE_NONE);
    cairo_font_options_set_hint_metrics(opts, CAIRO_HINT_METRICS_OFF);
    cairo_set_font_options(cr, opts);
    cairo_set_tolerance(cr, 0.01);

    puts(FT_Get_Postscript_Name(face));
    double scale = 48.0 / face->units_per_EM;
    int x = 0, y = 0;
    for (unsigned i = 0; i < count; ++i) {
        double dx = (x + pos[i].x_offset) * scale;
        double dy = (y + pos[i].y_offset) * scale;
        printf("%u %.17g %.17g\n", glyph[i].codepoint, dx, dy);
        cairo_glyph_t g = {glyph[i].codepoint, 48 + dx, 160 - 64 - dy};
        cairo_glyph_path(cr, &g, 1);
        cairo_fill(cr);
        x += pos[i].x_advance;
        y += pos[i].y_advance;
    }
    int failed = cairo_status(cr) || cairo_surface_write_to_png(image, argv[2]);
    cairo_font_options_destroy(opts);
    cairo_destroy(cr);
    cairo_surface_destroy(image);
    cairo_font_face_destroy(cf);
    hb_buffer_destroy(b);
    hb_font_destroy(font);
    hb_face_destroy(hbface);
    FT_Done_Face(face);
    FT_Done_FreeType(ft);
    return failed;
}
