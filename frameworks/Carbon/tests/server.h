#ifndef TIROL_CARBON_TEST_SERVER_H
#define TIROL_CARBON_TEST_SERVER_H
#include <stdint.h>
extern const char *server_focus;
int server_inject(const char *line);
int server_register_other(uint32_t code, uint32_t mods);
#endif
