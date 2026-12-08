"""The Python backend with one planted difference, to prove the sequence fuzzer can see it.

SEQFUZZ_MUTANT=zone   shots in the left wing are reported as the right wing
SEQFUZZ_MUTANT=login  login accepts any password
SEQFUZZ_MUTANT=history  a chat answer is never saved to the history
"""

import os

from app import models
from app.main import app  # noqa: F401  (uvicorn serves this)

mutant = os.getenv("SEQFUZZ_MUTANT", "")
if mutant == "zone":
    _real = models.zone_of

    def zone_of(x, y):
        z = _real(x, y)
        return type(z)("right_wing_3") if z.value == "left_wing_3" else z

    models.zone_of = zone_of
elif mutant == "login":
    from app.routers import auth

    auth.verify_password = lambda *args, **kwargs: True  # any password logs in
elif mutant == "history":
    from app.routers import chat

    chat.remember = lambda *args, **kwargs: None  # the chat is never saved to the history
