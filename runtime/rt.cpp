// Seto Script runtime, C++ layer: all that is left is the start-up glue for a program linked with libc
// (docs/RUNTIME.md). Everything else is Seto, in runtime/core/*.seto, and is linked either way. A program
// linked with `setoc --no-libc` starts in runtime/start.s and needs none of this; when that is the only way
// to link, this file goes away.
#include <cstdlib>

extern "C" {
long rt_init_c(char **envp);           // runtime/core/sys.seto
void rt_set_leak_hook(void *f);
void rt_leak_report();
long rt_conc_live();                   // runtime/core/conc.seto: tasks, channels and atomics alive
void rt_set_args(long argc, char **argv);  // runtime/core/io.seto
}
extern char **environ;

// Start-up while linked with libc: hand the environment to the Seto runtime, which decides whether
// SETO_DEBUG_LEAKS asks for the leak report (it then also poisons freed memory).
static struct LeakInit {
    LeakInit() {
        rt_set_leak_hook((void *)rt_conc_live);
        if (rt_init_c(environ)) std::atexit(rt_leak_report);
    }
} leak_init;

// glibc passes argc and argv to constructors; the Seto runtime wants them for args().
__attribute__((constructor)) static void args_init(int argc, char **argv, char **) { rt_set_args(argc, argv); }
