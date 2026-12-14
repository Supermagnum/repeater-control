// Co-sim + Unix-socket bridge for repeater-control FPGA plugin.
// Protocol: one JSON object per line.
//
// {"op":"ping"}
// {"op":"reset"}
// {"op":"set_att","le":1,"code":42}   // le=1..8; shifts 8 bits MSB-first, pulses that LE
// {"op":"status"}
//
// Response: {"ok":true,...} or {"ok":false,"error":"..."}

#include "Vsim_top.h"
#include "verilated.h"

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>

static vluint64_t main_time = 0;
double sc_time_stamp() { return static_cast<double>(main_time); }

static void tick(Vsim_top* top) {
    top->clk = 0;
    top->eval();
    main_time++;
    top->clk = 1;
    top->eval();
    main_time++;
}

static void settle(Vsim_top* top, int n = 4) {
    for (int i = 0; i < n; i++)
        tick(top);
}

static void do_reset(Vsim_top* top) {
    top->rst_n = 0;
    top->rf_att_data = 0;
    top->rf_att_clk = 0;
    top->rf_att_le = 0;
    for (int i = 0; i < 16; i++)
        tick(top);
    top->rst_n = 1;
    settle(top, 8);
}

static void shift_byte(Vsim_top* top, uint8_t code) {
    for (int i = 7; i >= 0; i--) {
        top->rf_att_data = (code >> i) & 1;
        settle(top, 2);
        top->rf_att_clk = 1;
        settle(top, 2);
        top->rf_att_clk = 0;
        settle(top, 2);
    }
    top->rf_att_data = 0;
}

static void pulse_le(Vsim_top* top, int le_index /*1..8*/) {
    uint8_t mask = static_cast<uint8_t>(1u << (le_index - 1));
    top->rf_att_le = mask;
    settle(top, 4);
    top->rf_att_le = 0;
    settle(top, 4);
}

static std::string json_escape(const std::string& s) {
    std::string o;
    for (char c : s) {
        if (c == '"' || c == '\\')
            o.push_back('\\');
        o.push_back(c);
    }
    return o;
}

// Minimal JSON helpers for the flat request objects this bridge accepts.
static int json_get_int(const std::string& line, const char* key, int def) {
    std::string pat = std::string("\"") + key + "\"";
    auto pos = line.find(pat);
    if (pos == std::string::npos)
        return def;
    pos = line.find(':', pos + pat.size());
    if (pos == std::string::npos)
        return def;
    return std::atoi(line.c_str() + pos + 1);
}

static std::string json_get_string(const std::string& line, const char* key) {
    std::string pat = std::string("\"") + key + "\"";
    auto pos = line.find(pat);
    if (pos == std::string::npos)
        return "";
    pos = line.find(':', pos + pat.size());
    if (pos == std::string::npos)
        return "";
    pos = line.find('"', pos + 1);
    if (pos == std::string::npos)
        return "";
    auto end = line.find('"', pos + 1);
    if (end == std::string::npos)
        return "";
    return line.substr(pos + 1, end - pos - 1);
}

static std::string json_get_op(const std::string& line) {
    return json_get_string(line, "op");
}

static std::string status_json(Vsim_top* top) {
    char buf[512];
    std::snprintf(
        buf,
        sizeof(buf),
        "{\"ok\":true,\"latches\":[%u,%u,%u,%u,%u,%u,%u,%u],\"shift\":%u,"
        "\"data\":%u,\"sclk\":%u,\"le\":%u}",
        top->latch0,
        top->latch1,
        top->latch2,
        top->latch3,
        top->latch4,
        top->latch5,
        top->latch6,
        top->latch7,
        top->shift_dbg,
        top->rf_att_data,
        top->rf_att_clk,
        top->rf_att_le);
    return std::string(buf);
}

static std::string handle(Vsim_top* top, const std::string& line) {
    std::string op = json_get_op(line);
    if (op == "ping")
        return "{\"ok\":true,\"pong\":true}";
    if (op == "reset") {
        do_reset(top);
        return "{\"ok\":true,\"reset\":true}";
    }
    if (op == "status")
        return status_json(top);
    if (op == "set_att") {
        int le = json_get_int(line, "le", 0);
        int code = json_get_int(line, "code", -1);
        if (le < 1 || le > 8)
            return "{\"ok\":false,\"error\":\"le must be 1..8\"}";
        if (code < 0 || code > 255)
            return "{\"ok\":false,\"error\":\"code must be 0..255\"}";
        shift_byte(top, static_cast<uint8_t>(code));
        pulse_le(top, le);
        // Also return which latches changed view
        return status_json(top);
    }
    if (op == "shift_bit") {
        int bit = json_get_int(line, "bit", 0) & 1;
        top->rf_att_data = bit;
        settle(top, 2);
        top->rf_att_clk = 1;
        settle(top, 2);
        top->rf_att_clk = 0;
        settle(top, 2);
        return status_json(top);
    }
    if (op == "pulse_le") {
        int le = json_get_int(line, "le", 0);
        if (le < 1 || le > 8)
            return "{\"ok\":false,\"error\":\"le must be 1..8\"}";
        pulse_le(top, le);
        return status_json(top);
    }
    return std::string("{\"ok\":false,\"error\":\"unknown op: ") + json_escape(op) + "\"}";
}

static int serve(Vsim_top* top, const char* sock_path) {
    unlink(sock_path);
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) {
        perror("socket");
        return 1;
    }
    sockaddr_un addr{};
    addr.sun_family = AF_UNIX;
    std::snprintf(addr.sun_path, sizeof(addr.sun_path), "%s", sock_path);
    if (bind(fd, reinterpret_cast<sockaddr*>(&addr), sizeof(addr)) < 0) {
        perror("bind");
        return 1;
    }
    chmod(sock_path, 0660);
    if (listen(fd, 4) < 0) {
        perror("listen");
        return 1;
    }
    std::fprintf(stderr, "fpga-bridge listening on %s\n", sock_path);

    for (;;) {
        int cfd = accept(fd, nullptr, nullptr);
        if (cfd < 0) {
            perror("accept");
            continue;
        }
        std::string buf;
        char tmp[1024];
        while (true) {
            ssize_t n = read(cfd, tmp, sizeof(tmp));
            if (n <= 0)
                break;
            buf.append(tmp, static_cast<size_t>(n));
            size_t nl;
            while ((nl = buf.find('\n')) != std::string::npos) {
                std::string line = buf.substr(0, nl);
                buf.erase(0, nl + 1);
                if (line.empty())
                    continue;
                std::string resp = handle(top, line);
                resp.push_back('\n');
                if (write(cfd, resp.data(), resp.size()) < 0)
                    break;
            }
        }
        close(cfd);
    }
    return 0;
}

int main(int argc, char** argv) {
    const char* sock = "/tmp/repeater-fpga.sock";
    bool selftest = false;
    for (int i = 1; i < argc; i++) {
        if (!std::strcmp(argv[i], "--socket") && i + 1 < argc)
            sock = argv[++i];
        else if (!std::strcmp(argv[i], "--selftest"))
            selftest = true;
    }

    Verilated::commandArgs(argc, argv);
    Vsim_top* top = new Vsim_top;
    do_reset(top);

    if (selftest) {
        // Module 1 primary LE1: code 0xA5 — other LE lines must stay unchanged
        shift_byte(top, 0xA5);
        pulse_le(top, 1);
        bool ok = top->latch0 == 0xA5 && top->latch1 == 0 && top->latch2 == 0
            && top->latch3 == 0 && top->latch4 == 0 && top->latch5 == 0
            && top->latch6 == 0 && top->latch7 == 0;
        // Module 2 primary LE3 (= latch2)
        shift_byte(top, 0x3C);
        pulse_le(top, 3);
        ok = ok && top->latch2 == 0x3C && top->latch0 == 0xA5 && top->latch1 == 0;
        std::printf(
            "selftest %s latch0=%u latch2=%u\n",
            ok ? "PASS" : "FAIL",
            top->latch0,
            top->latch2);
        delete top;
        return ok ? 0 : 1;
    }

    int rc = serve(top, sock);
    delete top;
    return rc;
}
