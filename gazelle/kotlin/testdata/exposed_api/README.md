# Exposed API Types

A caller keeps the dep for a type that a library member it calls names in its signature, and drops it when the caller never calls that member.
A caller that only names a class, calls a same-named member on another receiver, or calls an internal member gets no extra dep.
