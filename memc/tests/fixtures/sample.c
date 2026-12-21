#include <stdlib.h>

int main(void) {
    int local_value = 42;
    int *heap_value = malloc(sizeof(int));
    if (heap_value == NULL) {
        return 1;
    }

    *heap_value = local_value;
    int result = *heap_value - 42;
    free(heap_value);
    return result;
}
