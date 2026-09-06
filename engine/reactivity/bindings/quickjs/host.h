#ifndef POCKET_QJS_TEST_HOST_H
#define POCKET_QJS_TEST_HOST_H
#include "quickjs.h"
typedef struct QhHost QhHost;
QhHost *qh_install(JSContext *ctx);
int qh_drain(QhHost *host);
void qh_clear(QhHost *host); /* before context/runtime destruction */
void qh_free(QhHost *host);  /* after runtime destruction */
#endif
