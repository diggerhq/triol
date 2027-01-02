// Resolve Vulkan the same way as Indium. No linked Vulkan or Metal dependency.
#define VK_NO_PROTOTYPES
#include <vulkan/vulkan_core.h>
#include <dlfcn.h>
#include <stdio.h>
#include <string.h>

static int inspect(VkInstance instance, PFN_vkGetInstanceProcAddr get)
{
#define LOAD(name) PFN_##name name = (PFN_##name)get(instance, #name); \
    if (!name) { puts("missing " #name); return 20; }
    LOAD(vkDestroyCommandPool)
    LOAD(vkDestroySemaphore)
    LOAD(vkDestroyDevice)
    LOAD(vkEnumeratePhysicalDevices)
    LOAD(vkGetPhysicalDeviceProperties)
    LOAD(vkGetPhysicalDeviceFeatures2)
    LOAD(vkGetPhysicalDeviceQueueFamilyProperties)
    LOAD(vkGetPhysicalDeviceMemoryProperties)
#undef LOAD
    VkPhysicalDevice devices[16];
    uint32_t count = 16;
    if (vkEnumeratePhysicalDevices(instance, &count, devices) != VK_SUCCESS)
        return 21;
    for (uint32_t i = 0; i < count; ++i) {
        VkPhysicalDevice d = devices[i];
        VkPhysicalDeviceProperties p;
        vkGetPhysicalDeviceProperties(d, &p);
        if (p.deviceType != VK_PHYSICAL_DEVICE_TYPE_CPU ||
            VK_API_VERSION_VARIANT(p.apiVersion) || p.apiVersion < VK_API_VERSION_1_3)
            continue;
        VkPhysicalDeviceVulkan13Features f13 = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES };
        VkPhysicalDeviceVulkan12Features f12 = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_2_FEATURES, .pNext = &f13 };
        VkPhysicalDeviceVulkan11Features f11 = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES, .pNext = &f12 };
        VkPhysicalDeviceFeatures2 f = {
            .sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2, .pNext = &f11 };
        vkGetPhysicalDeviceFeatures2(d, &f);
        VkQueueFamilyProperties queues[32];
        uint32_t n = 32;
        vkGetPhysicalDeviceQueueFamilyProperties(d, &n, queues);
        const VkQueueFlags flags = VK_QUEUE_GRAPHICS_BIT | VK_QUEUE_COMPUTE_BIT |
                                   VK_QUEUE_TRANSFER_BIT;
        int queue = 0, coherent = 0;
        for (uint32_t j = 0; j < n; ++j)
            queue |= queues[j].queueCount && (queues[j].queueFlags & flags) == flags;
        VkPhysicalDeviceMemoryProperties mem;
        vkGetPhysicalDeviceMemoryProperties(d, &mem);
        const VkMemoryPropertyFlags mask = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT |
                                           VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;
        for (uint32_t j = 0; j < mem.memoryTypeCount; ++j)
            coherent |= (mem.memoryTypes[j].propertyFlags & mask) == mask;
        printf("%s API %u.%u timeline=%u queue=%d coherent=%d\n", p.deviceName,
               VK_API_VERSION_MAJOR(p.apiVersion), VK_API_VERSION_MINOR(p.apiVersion),
               f12.timelineSemaphore, queue, coherent);
        if (f12.timelineSemaphore && queue && coherent)
            return 0;
    }
    return 22;
}

static int probe(PFN_vkGetInstanceProcAddr get)
{
#define GLOBAL(name) PFN_##name name = (PFN_##name)get(NULL, #name); \
    if (!name) { puts("missing " #name); return 12; }
    GLOBAL(vkCreateInstance)
    GLOBAL(vkEnumerateInstanceLayerProperties)
    GLOBAL(vkEnumerateInstanceExtensionProperties)
#undef GLOBAL
    uint32_t layers = 0;
    if (vkEnumerateInstanceLayerProperties(&layers, NULL) != VK_SUCCESS)
        return 13;
    VkExtensionProperties extensions[128];
    uint32_t count = 128;
    if (vkEnumerateInstanceExtensionProperties(NULL, &count, extensions) != VK_SUCCESS)
        return 14;
    const char *surface = VK_KHR_SURFACE_EXTENSION_NAME;
    uint32_t i = 0;
    while (i < count && strcmp(extensions[i].extensionName, surface))
        ++i;
    if (i == count)
        return 15;
    const VkApplicationInfo app = { .sType = VK_STRUCTURE_TYPE_APPLICATION_INFO,
                                    .apiVersion = VK_API_VERSION_1_3 };
    const VkInstanceCreateInfo info = { .sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
        .pApplicationInfo = &app, .enabledExtensionCount = 1, .ppEnabledExtensionNames = &surface };
    VkInstance instance;
    VkResult result = vkCreateInstance(&info, NULL, &instance);
    if (result != VK_SUCCESS) {
        printf("vkCreateInstance returned %d\n", result);
        return 16;
    }
    PFN_vkDestroyInstance destroy = (PFN_vkDestroyInstance)get(instance, "vkDestroyInstance");
    if (!destroy)
        return 17;
    int rc = inspect(instance, get);
    destroy(instance, NULL);
    return rc;
}

int main(int argc, char **argv)
{
    const char *path = "/usr/lib/libvulkan.1.dylib";
#ifdef LOCAL_DRIVER
    path = LOCAL_DRIVER;
#endif
    const char *symbol = "vkGetInstanceProcAddr";
    if (argc > 1 && !strcmp(argv[1], "--missing-path"))
        path = "/usr/lib/tirol-absent-vulkan.dylib";
    else if (argc > 1 && !strcmp(argv[1], "--missing-symbol"))
        symbol = "vkTirolAbsentSymbol";
    else if (argc > 1)
        return 2;

    dlerror();
    void *handle = dlopen(path, RTLD_LAZY);
    if (!handle) {
        const char *error = dlerror();
        puts(error ? error : "no dlopen diagnostic");
        return error ? 10 : 30;
    }
    dlerror();
    PFN_vkGetInstanceProcAddr get = (PFN_vkGetInstanceProcAddr)dlsym(handle, symbol);
    const char *error = dlerror();
    if (error)
        puts(error);
    int rc = error ? (get ? 31 : 11) : (get ? probe(get) : 32);
    return dlclose(handle) ? 33 : rc;
}
