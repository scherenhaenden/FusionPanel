#include <stdio.h>
#include <unistd.h>
int main(void) {
    for (;;) {
        puts("fusionpanel-s48-workload-ready");
        fflush(stdout);
        sleep(2);
    }
}
