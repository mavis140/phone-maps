// A stand-in for PengVIn: loads libphone_maps.so, walks through a made-up city with Maps open.
// Usage: host <lib> <data folder/> <picture folder>
#define _GNU_SOURCE
#include "../sdk/pengvin-mod/include/pengvin_mod.h"
#include <assert.h>
#include <dlfcn.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#define IMAGE 0x0b06d000u
#define HEAP (8u << 20)
#define PUT(at, type, value) (*(type *)(at) = (value))
static uint8_t *base, *heap; static int bad, paints; static float px = 60, py = 0, turn = 0.5f;
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static void check(bool ok, const char *w) { printf("%s %s\n", ok ? "  ok  " : " FAIL ", w); bad += !ok; }
static void trap(void) { fprintf(stderr, "a host function the test does not provide was called\n"); abort(); }
static void say(uintptr_t c, pengvin_log_level_t l, pengvin_utf8_t m) { printf("       log: %.*s\n", (int)m.len, m.data); }
static bool rd(uintptr_t a, uint8_t *o, size_t n) {
    bool in = (a >= (uintptr_t)base && a + n <= (uintptr_t)base + IMAGE) || (a >= (uintptr_t)heap && a + n <= (uintptr_t)heap + HEAP);
    if (in) memcpy(o, (void *)a, n);
    return in;
}
static const char *names[32]; static float way[2]; static int ways, sets, offs; static int nnames;
static uint64_t resolve(pengvin_utf8_t n) { names[nnames] = strndup((char *)n.data, n.len); return ++nnames; }
static bool exists(uint64_t h) { return true; }
static float lo(uint64_t v) { uint32_t b = v; float f; memcpy(&f, &b, 4); return f; }
static bool invoke(uint64_t h, const uint64_t *a, size_t n, uint64_t *r, size_t cap) {
    const char *s = names[h - 1]; float f; memset(r, 0, cap * 8);
    if (strstr(s, "PED_ID")) r[0] = 5, r[1] = 1;
    else if (strstr(s, "EXIST")) r[0] = 1;
    else if (strstr(s, "ENTITY_COORDS")) { float v[4] = {px, py, 4, 0}; memcpy(r, v, 16); }
    else if (strstr(s, "HEADING")) memcpy(r, &turn, 4);
    else if (strstr(s, "APPROX")) { f = lo(a[0]) < -100 - 40 * sinf(lo(a[1]) / 90) ? -12 : 4; memcpy(r, &f, 4); }
    else if (strstr(s, "FOW")) r[0] = (uint32_t)a[2] == 0x36548962 && lo(a[0] >> 32) < 380;
    else if (strstr(s, "IN_ANY_VEHICLE")) r[0] = 0;
    else if (strstr(s, "SET_NEW_WAYPOINT")) { assert(n == 4 && !a[3]); way[0] = lo(a[0]); way[1] = lo(a[1]); ways = 1; sets++; }
    else if (strstr(s, "WAYPOINT_ACTIVE")) r[0] = ways;
    else if (strstr(s, "WAYPOINT_COORDS")) memcpy(r, way, 8);
    else if (strstr(s, "WAYPOINT_OFF")) { ways = 0; offs++; }
    else if (strstr(s, "COLOR_FROM_NAME")) for (int i = 1; i < 5; i++) *(int *)a[i] = 40 * i;
    return true;
}
static uintptr_t script(void) { return 1; }
static pengvin_phone_app_t app; static uint8_t screen[512 * 1024 * 4];
static uint32_t add(uintptr_t c, const pengvin_phone_app_t *a) { app = *a; return 3; }
static bool paint(uintptr_t c, uint32_t i, const uint8_t *p, size_t n) { assert(i == 3 && n == sizeof screen); memcpy(screen, p, n); paints++; return true; }
static bool wide, reverse; static struct { char id[32]; pengvin_key_chord_t key; pengvin_pad_chord_t pad; bool eats; } acts[32]; static int nacts;
static pengvin_action_id_t action(uintptr_t c, const pengvin_action_desc_t *d) {
    snprintf(acts[nacts].id, 32, "%.*s", (int)d->id.len, d->id.data); acts[nacts].key = d->default_key; acts[nacts].pad = d->default_pad; acts[nacts].eats = d->consume; return ++nacts;
}
static bool binding(uintptr_t c, pengvin_action_id_t id, pengvin_key_chord_t *k, pengvin_pad_chord_t *p) { *k = acts[id - 1].key; *p = acts[id - 1].pad; return true; }
static void bind(const char *id, int vk) { for (int i = 0; i < nacts; i++) if (!strcmp(acts[i].id, id)) { acts[i].key.vk = vk; return; } abort(); }
static pengvin_config_id_t setting(uintptr_t c, pengvin_utf8_t k, pengvin_utf8_t l, pengvin_utf8_t d, bool v, pengvin_config_bool_fn f, uintptr_t u) { return 1; }
static bool setting_now(uintptr_t c, pengvin_config_id_t id) { return reverse; }
static pengvin_mod_callbacks_t cb = {.size = sizeof cb};
static void run(double s, bool ready) { for (double end = now() + s; now() < end; usleep(8000)) cb.tick(cb.user, 0, .016, ready); }
static bool key(int k, bool down) { return cb.on_key(cb.user, k, down, 0, 0); }
static void tap(int k) { check(key(k, true), "the key is the map's"); key(k, false); }
static uint32_t pad(uint32_t b) { pengvin_pad_t p = {0}; p.buttons = b; return cb.on_gamepad(cb.user, 0, true, &p); }
static bool blue(int x, int y) { const uint8_t *p = screen + (y * (wide ? 1024 : 512) + x) * 4; return p[2] > p[0] + 60; }
static bool green(int x, int y) { const uint8_t *p = screen + (y * (wide ? 1024 : 512) + x) * 4; return p[1] > p[0] + 30 && p[1] > p[2] + 10; }
static void save(const char *dir, const char *name) {
    char path[4096]; snprintf(path, sizeof path, "%s/%s.pam", dir, name); FILE *f = fopen(path, "wb");
    fprintf(f, "P7\nWIDTH %d\nHEIGHT %d\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", wide ? 1024 : 512, wide ? 512 : 1024); fwrite(screen, 1, sizeof screen, f); fclose(f);
}
static uint8_t *top; static uint8_t *room(size_t n) { uint8_t *p = top; top += (n + 15) & ~15ul; assert(top < heap + HEAP); return p; }
// The title's flat map, with one square of park (x 0 to 1024, y 0 to 1024) in the land's layer.
static uint8_t *late;
static void flat_map(void) {
    uint8_t *map = room(0x140), *group = room(0x310), *tiles = room(504 * 8), *none = room(0x60);
    PUT(base + 0x7bc7e60, uint8_t *, map); PUT(map + 0x128, uint32_t, 1); PUT(map + 0x130, uint8_t *, group);
    memset(group, 0x80, 16);
    static const uint32_t layers[] = {0x50a8f09d, 0x83e38b3e, 0x111a2c7, 0xaecff463, 0xb8ba6c10};
    uint8_t *empty = room(504 * 8); for (int i = 0; i < 504; i++) PUT(empty + i * 8, uint8_t *, none), PUT(tiles + i * 8, uint8_t *, none);
    for (int i = 0; i < 5; i++) {
        uint8_t *e = group + 0x10 + i * 0x30; group[i] = i;
        PUT(e, uint32_t, layers[i]); PUT(e + 8, uint8_t *, i == 1 ? tiles : empty); PUT(e + 0x10, uint16_t, 504);
    }
    uint8_t *tile = room(0x60), *dict = room(0x40), *items = room(8), *item = room(0x100), *lod = room(16), *models = room(8), *model = room(0x80);
    uint8_t *parts = room(8), *part = room(0xc0), *clus = room(16), *holder = room(0x40), *vert = room(0x80 + 4 * 20), *tri = room(12 + 16 + 8 + 8), *off = room(0x80);
    PUT(tiles + 266 * 8, uint8_t *, tile); PUT(tile + 0x30, uint8_t *, dict); late = dict; PUT(dict + 0x28, uint16_t, 1); PUT(dict + 0x30, uint8_t *, items);
    PUT(items, uint8_t *, item); PUT(item + 0x50, uint8_t *, lod); PUT(lod, uint8_t *, models); PUT(lod + 8, uint16_t, 1); PUT(models, uint8_t *, model);
    PUT(model + 8, uint8_t *, parts); PUT(model + 0x10, uint16_t, 1); PUT(parts, uint8_t *, part);
    PUT(part + 0x40, uint8_t *, clus); PUT(part + 0x58, uint32_t, 0x20 + 20); PUT(part + 0x68, uint8_t *, vert); PUT(part + 0x90, uint8_t *, off);
    PUT(clus, uint8_t *, holder); PUT(holder + 8, uint32_t, 11); PUT(holder + 0x18, uint8_t *, tri);
    PUT(vert, uint32_t, 0x4042); vert[0x6c] = 2; for (int i = 0; i < 3; i++) PUT(vert + 0x70 + i * 4, float, 1024.f / 16777215);
    for (int i = 0; i < 4; i++) { // y's low byte, x in 24 bits, the rest of y, z
        uint8_t *p = vert + 0x80 + i * 8; if (i & 1) p[1] = p[2] = p[3] = 255; if (i & 2) p[0] = p[4] = p[5] = 255;
        vert[0x80 + 32 + 32 + i * 4 + 1] = 5;
    }
    for (int i = 0; i < 32; i++) PUT(off + i * 4, uint32_t, 0x80);
    PUT(off + 16, uint32_t, 0x80 + 32); PUT(off + 96, uint32_t, 0x80 + 48); PUT(off + 100, uint32_t, 0x80 + 64);
    PUT(tri, uint32_t, 0x80000001); PUT(tri + 4, uint32_t, 2); PUT(tri + 8, uint32_t, 4);
    PUT(tri + 28, uint32_t, 0 | 1 << 7 | 2 << 14); PUT(tri + 32, uint32_t, 1 | 3 << 7 | 2 << 14); for (int i = 0; i < 4; i++) PUT(tri + 36 + i * 2, uint16_t, i);
}
int main(int c, char **v) {
    setvbuf(stdout, 0, _IOLBF, 0);
    base = mmap(0, IMAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0); heap = calloc(1, HEAP); top = heap + 0x400000; flat_map();
    // Streets every 80 m, 20 x 20 to a region, 4 regions; each crossing leads east and north.
    PUT(base + 0xa9e88c0, uint8_t *, heap);
    for (int g = 0; g < 4; g++) {
        uint8_t *r = heap + 0x20000 + g * 0x100, *nodes = heap + 0x100000 + g * 0x20000, *links = heap + 0x200000 + g * 0x20000;
        PUT(heap + 0xc30 + (100 + g) * 8, uint8_t *, r); PUT(r, uint8_t *, nodes); PUT(r + 8, uint16_t, 400); PUT(r + 16, uint8_t *, links);
        for (int i = 0; i < 400; i++) {
            uint8_t *n = nodes + i * 0x34; int x = i % 20, y = i / 20, k = 0;
            float gx = (g % 2 ? 0 : -1600) + x * 80 + 40, gy = (g / 2 ? 0 : -1600) + y * 80 + 40;
            PUT(n, float, gx); PUT(n + 4, float, gy); PUT(n + 8, float, 4); PUT(n + 0x14, uint16_t, 100 + g); PUT(n + 0x26, uint16_t, i * 2);
            PUT(n + 0x24, uint16_t, x == 2 ? 0x4e40 : 0x4900);
            for (int d = 0; d < 2; d++) {
                int tx = x + !d, ty = y + d, tg = g;
                if (tx == 20) { if (g % 2) continue; tx = 0; tg++; }
                if (ty == 20) { if (g / 2) continue; ty = 0; tg += 2; }
                uint8_t *l = links + (i * 2 + k++) * 0x20;
                PUT(l + 4, uint32_t, (100 + tg) | (ty * 20 + tx) << 16); PUT(l + 8, float, 4); l[0x1a] = l[0x1b] = x == 2 && d ? 2 : 1;
            }
            n[0x2c] = k;
        }
    }
    uint8_t *keeper = heap + 0x300000, *entry = keeper + 0x400;
    PUT(base + 0x7bc7ea8, uint8_t *, keeper); PUT(keeper + 0x120, uint8_t *, keeper + 0x200); PUT(keeper + 0x128, uint32_t, 11);
    PUT(keeper + 0x200 + 6 * 8, uint8_t *, entry); PUT(entry, uint32_t, 0x36548962);
    static pengvin_host_api_t h; for (size_t i = 0; i < sizeof h / 8; i++) ((void **)&h)[i] = trap;
    h.abi_version = PENGVIN_MOD_ABI_VERSION; h.size = sizeof h; h.title_base = (uintptr_t)base; h.title_image_size = IMAGE; h.title_timestamp = 1794606036;
    h.mod_id = (pengvin_utf8_t){(const uint8_t *)"phone-maps", 10}; h.data_dir = (pengvin_utf8_t){(const uint8_t *)v[2], strlen(v[2])}; h.log = say;
    h.natives.resolve = resolve; h.natives.exists = exists; h.natives.invoke = invoke; h.natives.script_thread = script; h.memory.read = rd;
    h.actions.register_action = action; h.actions_ext.get_binding = binding; h.config.register_bool = setting; h.config.get_bool = setting_now; h.phone.add = add; h.phone.paint = paint;
    void *lib = dlopen(v[1], RTLD_NOW | RTLD_LOCAL); if (!lib) { puts(dlerror()); return 1; }
    bool (*start)(const pengvin_host_api_t *, pengvin_mod_callbacks_t *) = dlsym(lib, "pengvin_mod_entry");
    if (getenv("OTHER_BUILD")) { h.title_timestamp++; check(!start(&h, &cb) && !app.name.len, "another build of the title is refused"); return bad; }
    check(start(&h, &cb) && app.name.len == 4, "it loads and adds its app");
    run(.3, false); check(nacts == 9 && !acts[0].eats && !acts[8].eats, "nine keys are in the menu, and none is kept from the title outside the map");
    check(!key(0x0d, true) && !key(0x0d, false) && !pad(4) && !pad(0), "closed, no key is the map's");
    // For a while the square is only announced: that must not put the mod off it.
    run(9, true); PUT(late, uint8_t *, base + 0x619bb68); run(2, true); check(!paints, "nothing is drawn while it is closed");
    app.on_opened(app.user); run(1.5, true); check(paints > 0, "it draws once opened"); save(v[3], "open");
    check(green(300, 300) && blue(50, 900), "the park read from the title's memory is where it belongs, the sea around it");
    int still = paints; run(.5, true); check(paints - still < 6, "standing still costs next to nothing");
    still = paints; for (int i = 0; i < 60; i++) { px += 1.5f; py += 1; run(.016, true); } check(paints - still > 15, "it follows you");
    tap(0x0d); run(.1, true); check(!sets, "Enter without the crosshair does nothing");
    check(!cb.on_mouse(cb.user, 0, 5, 5, 0), "moving the mouse is left to the phone");
    for (int i = 0; i < 20; i++) check(cb.on_mouse(cb.user, 1, -10, 0, 0) || i, "dragging is the map's");
    cb.on_mouse(cb.user, 0, 0, 0, 0); run(.4, true); check(!sets, "a drag is no click");
    cb.on_mouse(cb.user, 1, 0, 0, 0); cb.on_mouse(cb.user, 0, 0, 0, 0); run(.6, true);
    check(sets == 1 && fabsf(way[0] - px - 160) < 6 && fabsf(way[1] - py) < 6, "a click sets the waypoint 200 pixels east, 160 m"); save(v[3], "waypoint");
    tap(0x0d); run(.4, true); printf("       sets %d offs %d at %.0f %.0f\n", sets, offs, way[0] - px, way[1] - py); check(offs == 1 && !ways, "Enter on it takes it away");
    way[0] = px + 100; way[1] = py + 100; ways = 1; run(.6, true); app.on_wheel(app.user, -12); run(1.2, true); save(v[3], "far"); check(blue(400, 900), "far off");
    key(0x26, true); run(.5, true); key(0x26, false); run(.3, true); tap(0x09);
    tap(0x20); run(1.5, true); save(v[3], "city");
    // On its side.
    app.on_wheel(app.user, 12); run(.8, true); app.on_wheel(app.user, -5); wide = true; app.on_rotated(app.user, true); run(1, true); save(v[3], "wide");
    check(green(900, 100) && green(512, 60), "turned, the park fills the wide screen");
    int was = sets; ways = 0; run(.3, true); cb.on_mouse(cb.user, 1, -60, 0, 0); cb.on_mouse(cb.user, 0, 0, 0, 0); run(.2, true); tap(0x0d); run(.3, true);
    check(sets == was + 1 && way[0] > px + 20 && fabsf(way[1] - py) < 3, "a waypoint is set at the ring there too"); save(v[3], "wide-pin");
    wide = false; app.on_rotated(app.user, false); run(.5, true); save(v[3], "again"); check(green(210, 270), "and upright again");
    // Other keys: the menu closes the app, so they are read as it opens.
    app.on_closed(app.user, 3); bind("waypoint", 'G'); bind("move-right", 'H'); app.on_opened(app.user); run(.4, true);
    was = sets; ways = 0; run(.3, true); check(!key(0x0d, true), "Enter isn't the map's any more"); key(0x0d, false);
    key('H', true); run(.5, true); key('H', false); run(.3, true); tap('G'); run(.3, true); check(sets == was + 1 && way[0] > px + 50, "the new keys work");
    check(pad(1 << 9) == 1 << 9 && !pad(0) && !pad(1 << 3) && !pad(0), "a controller's arrow is the map's, B isn't");
    check(!app.on_press(app.user, PENGVIN_PHONE_BACK, false), "Back closes it"); app.on_closed(app.user, 0);
    run(.1, true); still = paints; run(.4, true); check(paints == still, "closed, it stops drawing");
    run(1, true);
    double t = now(); cb.shutdown(cb.user); check(now() - t < 1, "it stops cleanly");
    puts(bad ? "FAILED" : "all good"); return bad;
}
