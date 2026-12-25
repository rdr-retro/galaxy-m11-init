package android.hardware.camera2;

import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;

/** Una clave: su nombre, su número en el controlador y cómo se lee. */
class Dato {
    final String name;
    final int tag, type;
    final char kind;
    Dato(String name, int tag, char kind, int type) { this.name = name; this.tag = tag; this.kind = kind; this.type = type; }
    @Override public boolean equals(Object o) { return o instanceof Dato && ((Dato) o).name.equals(name) && o.getClass() == getClass(); }
    @Override public int hashCode() { return name.hashCode(); }
    @Override public String toString() { return "Key(" + name + ")"; }

    static ArrayList<Dato> of(Class<?> c) {
        ArrayList<Dato> l = new ArrayList<>();
        try {
            for (Field f : c.getDeclaredFields()) if (Modifier.isStatic(f.getModifiers()) && Modifier.isPublic(f.getModifiers())) {
                Object v = f.get(null);
                if (v instanceof Dato) l.add((Dato) v);
            }
        } catch (IllegalAccessException e) { throw new AssertionError(e); }
        return l;
    }
}
