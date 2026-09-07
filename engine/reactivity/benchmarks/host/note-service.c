/* Deterministic implementation of Note's documented svc contract. Transport,
 * filesystem and physical keyboard latency are excluded from this fixture. */
#include "quickjs.h"
#include <stdio.h>
#include <string.h>
static int frame, warm, loaded, copies, bad_copy;
static const char *load = "{\"t\":\"load\",\"text\":\"# Bench\\n\\n"
                          "One line of benchmark text.\\nTwo lines of benchmark text.\\n"
                          "Three lines of benchmark text.\\nFour lines of benchmark text.\\n"
                          "Five lines of benchmark text.\\nSix lines of benchmark text.\\n"
                          "Seven lines of benchmark text.\\nEight lines of benchmark text.\\n"
                          "Nine lines of benchmark text.\\nTen lines of benchmark text.\\n\"}\n";
int bench_note_frame(int index, int is_warm)
{
    frame = index;
    warm = is_warm;
    /* Note's host contract routes a chrome click through hover focus + CIRCLE. */
    return is_warm && index == 2 ? 8192 : 0;
}
static JSValue open_service(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv)
{
    (void)self;
    (void)argc;
    (void)argv;
    return JS_NewBool(ctx, 1);
}
static JSValue poll_service(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv)
{
    (void)self;
    (void)argc;
    (void)argv;
    if (!loaded)
    {
        loaded = 1;
        return JS_NewString(ctx, load);
    }
    if (warm)
        return JS_NewString(ctx, frame == 1 ? "{\"t\":\"mouse\",\"x\":414,\"y\":15,\"d\":false}\n" : "");
    const char *event = "";
    switch (frame % 16)
    {
    case 0:
    case 13:
        event = load;
        break;
    case 1:
        event = "{\"t\":\"ch\",\"s\":\"abc\"}\n";
        break;
    case 2:
        event = "{\"t\":\"key\",\"k\":\"Left\",\"sh\":true}\n";
        break;
    case 3:
        event = "{\"t\":\"paste\",\"text\":\"Q\"}\n";
        break;
    case 4:
    case 11:
        event = "{\"t\":\"key\",\"k\":\"Undo\"}\n";
        break;
    case 5:
    case 12:
        event = "{\"t\":\"key\",\"k\":\"Redo\"}\n";
        break;
    case 6:
        event = "{\"t\":\"key\",\"k\":\"Backspace\"}\n";
        break;
    case 7:
        event = "{\"t\":\"key\",\"k\":\"Home\"}\n";
        break;
    case 8:
        event = "{\"t\":\"key\",\"k\":\"End\",\"sh\":true}\n";
        break;
    case 9:
        event = "{\"t\":\"key\",\"k\":\"Copy\"}\n";
        break;
    case 10:
        event = "{\"t\":\"key\",\"k\":\"Enter\"}\n";
        break;
    case 14:
        event = "{\"t\":\"scroll\",\"dy\":-40}\n";
        break;
    case 15:
        event = "{\"t\":\"mouse\",\"x\":100,\"y\":90,\"d\":false}\n";
        break;
    }
    return JS_NewString(ctx, event);
}
static JSValue send_service(JSContext *ctx, JSValueConst self, int argc, JSValueConst *argv)
{
    (void)self;
    if (!argc)
        return JS_UNDEFINED;
    const char *s = JS_ToCString(ctx, argv[0]);
    if (!s)
        return JS_EXCEPTION;
    if (strstr(s, "\"t\":\"copy\""))
    {
        copies++;
        if (strcmp(s, "{\"t\":\"copy\",\"text\":\"ab# Bench\"}"))
        {
            bad_copy++;
            fprintf(stderr, "unexpected selection: %s\n", s);
        }
    }
    JS_FreeCString(ctx, s);
    return JS_UNDEFINED;
}
int bench_note_install(JSContext *ctx, JSValue global)
{
    JSValue ui = JS_GetPropertyStr(ctx, global, "ui");
    int rc = JS_SetPropertyStr(ctx, ui, "svcOpen", JS_NewCFunction(ctx, open_service, "svcOpen", 1));
    rc |= JS_SetPropertyStr(ctx, ui, "svcPoll", JS_NewCFunction(ctx, poll_service, "svcPoll", 0));
    rc |= JS_SetPropertyStr(ctx, ui, "svcSend", JS_NewCFunction(ctx, send_service, "svcSend", 1));
    JS_FreeValue(ctx, ui);
    return rc;
}
int bench_note_verify(int count)
{
    int expected = count > 9 ? (count - 10) / 16 + 1 : 0;
    if (copies != expected || bad_copy)
    {
        fprintf(stderr, "Note editing oracle: copies=%d expected=%d bad=%d\n", copies, expected, bad_copy);
        return 0;
    }
    return 1;
}
