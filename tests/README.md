Integration tests live here. Unit tests stay next to the code.

`gnome-extension.test.js` covers the pure protocol/geometry modules of the
optional GNOME extension and runs with the system gjs:

```bash
gjs -m tests/gnome-extension.test.js
```
