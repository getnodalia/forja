## Español

- Los iconos que quedaban con el estilo antiguo (inicio, guardar, las plantillas, Preferencias y la casa del cubo de vistas) son ya los de Nodalia.
- Administrador de estilos de cota: DIMSTYLE abre una ventana para crear, modificar, sobrescribir, comparar y renombrar estilos, con vista previa en vivo, y -DIMSTYLE funciona en la línea de órdenes. Escribir `_` delante de una orden abre también su cuadro de diálogo.
- `-ATTEDIT`, atributo a atributo, cambia también la posición, la altura, el ángulo y el estilo de texto.
- `-LAYER` guarda, restaura, renombra y borra estados de capa (opción stAte), y `-RENAME` renombra configuraciones de ventanas.
- La interfaz usa las tipografías propias de Nodalia: Nodalia Arco Técnica, y Nodalia Arco Mono para el código y los valores. El coreano, el árabe, el persa, el kurdo y el armenio se ven con letras del mismo dibujo.
- Puedes guardar también como `.for`, la extensión propia de Forja (es el mismo dibujo que un `.dwg`; el formato por defecto no cambia).
- Los DWG de 2000 a 2018 que el lector propio de Nodalia cubre por completo se abren con él; el resto se abre como antes. Guardar DWG no cambia.
- `DIM` es ahora un acotado inteligente: elige el tipo de cota según lo que selecciones (línea, círculo, arco o dos puntos), se queda activo y ofrece Angular, línea base, continuar, ordenadas, alinear, distribuir, capa y deshacer. DIMCONTINUE y DIMBASELINE permiten elegir la cota de partida.
- Al copiar objetos juntos se mantienen sus vínculos: el sombreado copiado con su contorno y la cota copiada con su objeto siguen a las copias, y copiar un grupo entero crea un grupo nuevo. Las cotas actualizan su medida al escalarlas o estirarlas.
- Las referencias externas se editan en su sitio: REFEDIT sobre una xref y REFCLOSE Guardar escriben los cambios en el dibujo de origen, conservan la versión anterior como `.bak` y recargan la referencia. No escribe nada si el archivo ha cambiado entretanto, está abierto o es de solo lectura.
- Al guardar dibujos de AutoCAD ya no se pierden datos en tres casos: las directrices múltiples de archivos 2000–2004 siguen siendo directrices múltiples (antes se convertían en líneas y texto), las presentaciones en pulgadas de un dibujo métrico siguen en pulgadas, y el texto de una cota que no se ha editado no se mueve.

## English

- The icons still in the old style (home, save, the templates, Preferences and the view cube's house) are now Nodalia's own.
- Dimension Style Manager: DIMSTYLE opens a window to create, modify, override, compare and rename styles with a live preview, and -DIMSTYLE works at the command line. A leading `_` on a command also opens its dialog.
- `-ATTEDIT`, one attribute at a time, also changes the position, height, angle and text style.
- `-LAYER` saves, restores, renames and deletes layer states (the stAte option), and `-RENAME` renames viewport configurations.
- The interface uses Nodalia's own typefaces: Nodalia Arco Técnica, and Nodalia Arco Mono for code and values. Korean, Arabic, Persian, Kurdish and Armenian are drawn in the same style.
- You can also save as `.for`, Forja's own extension (the same drawing as a `.dwg`; the default format does not change).
- DWG files from 2000 to 2018 that Nodalia's own reader covers completely open with it; the rest open as before. Saving DWG is unchanged.
- `DIM` is now smart dimensioning: it picks the kind of dimension from what you select (a line, circle, arc or two points), stays active and offers Angular, Baseline, Continue, Ordinate, Align, Distribute, Layer and Undo. DIMCONTINUE and DIMBASELINE let you select the dimension to start from.
- Objects copied together stay linked: a hatch copied with its boundary and a dimension copied with its object follow the copies, and copying a whole group makes a new group. Dimensions update their measurement when scaled or stretched.
- External references are edited in place: REFEDIT on an xref and REFCLOSE Save write the changes into the referenced drawing, keep the previous version as `.bak` and reload the reference. Nothing is written if the file changed meanwhile, is open or is read-only.
- Saving AutoCAD drawings no longer loses data in three cases: multileaders from 2000–2004 files stay multileaders (they were broken into lines and text), layouts in inches inside a metric drawing stay in inches, and the text of a dimension that was not edited does not move.
