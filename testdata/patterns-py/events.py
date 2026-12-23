# Untyped Observer: no listener type, just callbacks kept in `self.handlers`.


class Emitter:
    def __init__(self):
        self.handlers = []

    def on(self, handler):
        self.handlers.append(handler)

    def emit(self, event):
        for handler in self.handlers:
            handler(event)
