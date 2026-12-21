#include <stdlib.h>

struct Node {
    int value;
    struct Node *next;
};

struct Pair {
    int first;
    int second;
};

static struct Node *make_node(int value, struct Node *next) {
    struct Node *node = malloc(sizeof(struct Node));
    if (node == NULL) {
        return NULL;
    }
    node->value = value;
    node->next = next;
    return node;
}

static int inspect_list(struct Node *head, struct Node *cycle) {
    int sum = 0;
    struct Node *cur = head;
    /* Good breakpoint target: line 27 (or function name `inspect_list`) */
    while (cur != NULL) {
        sum += cur->value;
        cur = cur->next;
    }
    return sum + cycle->value;
}

int main(void) {
    int stack_val = 42;
    int *stack_ptr = &stack_val;
    struct Pair pair = {7, 8};
    int nums[3] = {1, 2, 3};
    struct Node *empty = NULL;

    /* 3-node singly linked list: 10 -> 20 -> 30 -> NULL */
    struct Node *n3 = make_node(30, NULL);
    struct Node *n2 = make_node(20, n3);
    struct Node *head = make_node(10, n2);

    /* 2-node cycle: 100 <-> 200 */
    struct Node *cycle_a = make_node(100, NULL);
    struct Node *cycle_b = make_node(200, cycle_a);
    if (head == NULL || n2 == NULL || n3 == NULL || cycle_a == NULL ||
        cycle_b == NULL) {
        free(head);
        free(n2);
        free(n3);
        free(cycle_a);
        free(cycle_b);
        return 1;
    }
    cycle_a->next = cycle_b;

    int total = inspect_list(head, cycle_a);
    int result = total + *stack_ptr + pair.first + pair.second + nums[0] +
                 (empty == NULL ? 0 : 1);

    /* Clean up */
    cycle_a->next = NULL;
    free(cycle_b);
    free(cycle_a);
    free(head);
    free(n2);
    free(n3);

    return result == 218 ? 0 : 1;
}
