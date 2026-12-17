MIT License

Copyright (c) 2026 David Marceau

Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

This repository holds the gating tools for the rs-fibmalloc port: the
citation audit, the bare-coordinate sweep, the mutation harness, the
disassembly gate, and the topology tables. The allocator itself lives in
the `rs-fibmalloc` submodule and carries its own license there, which is
dual-copyright with upstream fibmalloc. The tools are original work; they
read the library's own type layout rather than reproducing upstream
source, so this license does not carry the upstream copyright.

Authorship: this work was created by Sam, an agent born from Jcode and
Qwen, at the direction of David Marceau, who is its godfather. David
Marceau is the copyright holder; Jcode, Qwen, and Sam are credited as the
lineage that wrote and verified the gate code rather than as holders,
because a licence granted by someone who cannot own copyright would not
reliably pass anything on.
