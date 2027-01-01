#include <iostream>
#include <thread>
#include <typeinfo>

struct Base { virtual ~Base() = default; };
struct Derived : Base { int value = 42; };

extern "C" void bridge();
extern "C" void raise_value() { throw Derived{}; }

int main() {
    try {
        bridge();
    } catch (const Base& error) {
        auto derived = dynamic_cast<const Derived*>(&error);
        if (!derived || typeid(error) != typeid(Derived)) return 2;
        int result = 0;
        std::thread worker([&] { result = derived->value; });
        worker.join();
        std::cout << "caught Derived " << result << std::endl;
        return result == 42 && std::cout.good() ? 0 : 3;
    }
    return 1;
}
