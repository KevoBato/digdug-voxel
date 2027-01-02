// The game library, from src/ios.rs. Keep the two in step.
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct DdApp DdApp;
typedef struct DdSynth DdSynth;

// Buttons, as in src/pad.rs.
enum {
    DD_A = 1 << 0, DD_B = 1 << 1, DD_X = 1 << 2, DD_Y = 1 << 3,
    DD_LB = 1 << 4, DD_RB = 1 << 5, DD_LT = 1 << 6, DD_RT = 1 << 7,
    DD_BACK = 1 << 8, DD_START = 1 << 9, DD_L3 = 1 << 10, DD_R3 = 1 << 11,
    DD_UP = 1 << 12, DD_DOWN = 1 << 13, DD_LEFT = 1 << 14, DD_RIGHT = 1 << 15,
};

typedef struct {
    uint32_t buttons;
    uint32_t pad;  // 0 touch, 1 Xbox, 2 PlayStation, 3 Nintendo, 4 other
    float left[2], right[2];  // -1 to 1, right and up positive
    uint32_t tapped;
    int32_t tap[2];  // screen pixels
    uint32_t insets[4];  // left, top, right, bottom, in pixels
} DdInput;

enum { DD_PLAYING = 1, DD_MENU_OPEN = 2 };

DdApp *dd_open(const char *folder, char *error, size_t size);
bool dd_install_zip(const char *zip, const char *folder, char *error, size_t size);
int32_t dd_frame(DdApp *app, const DdInput *input, float dt, uint32_t w, uint32_t h, char *error, size_t size);
void dd_lost(DdApp *app);
void dd_pause(DdApp *app);
DdSynth *dd_synth(DdApp *app);
void dd_sound(DdSynth *synth, float *out, uint32_t count);
bool dd_draw_test(uint32_t w, uint32_t h, char *error, size_t size);
