# Lazy Singleton: `Registry` is created on the first `get_instance()` call.

_instance = None


class Registry:
    def names(self):
        return []


def get_instance():
    global _instance
    if _instance is None:
        _instance = Registry()
    return _instance
