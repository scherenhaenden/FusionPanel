#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
int main(void) {
    int s = socket(AF_INET, SOCK_STREAM, 0), one = 1;
    struct sockaddr_in a = {0}; a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_ANY); a.sin_port = htons(8080);
    setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    if (s < 0 || bind(s, (struct sockaddr *)&a, sizeof(a)) || listen(s, 8)) return 1;
    for (;;) {
        int c = accept(s, 0, 0); if (c < 0) continue;
        char buf[1024]; (void)read(c, buf, sizeof(buf));
        const char response[] = "HTTP/1.0 200 OK\r\nContent-Length: 14\r\n\r\npodman-preview";
        (void)write(c, response, sizeof(response)-1); close(c);
    }
}
