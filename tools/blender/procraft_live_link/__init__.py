# SPDX-License-Identifier: GPL-3.0-or-later
"""ProCraft Live Link: shows pictures painted in ProCraft on models as they are painted.

In ProCraft, turn on Actions > Share > Live Link and pick where the picture is kept. Here, in the
3D view's sidebar (N) under ProCraft, Link Picture puts that file on the selected object; from then
on, each time ProCraft writes it, it is read again. A linked image is an ordinary image with a mark
on it, so it saves with the .blend file and goes on updating when that is opened again.
"""

bl_info = {
    "name": "ProCraft Live Link",
    "author": "danielcornelius500",
    "version": (1, 0, 0),
    "blender": (3, 6, 0),
    "location": "3D View and Image Editor > Sidebar (N) > ProCraft",
    "description": "Pictures painted in ProCraft update on your models as you paint",
    "category": "Material",
}

import os

import bpy
from bpy.app.handlers import persistent
from bpy.props import BoolProperty, StringProperty
from bpy.types import Operator, Panel

MARK = "procraft_live"
EVERY = 0.4
CHANNELS = {"color": "Base Color", "roughness": "Roughness", "metallic": "Metallic", "normal": "Normal"}

# Each linked image's file as it was last read (its time and size), and as it was last looked at.
_read = {}
_looked = {}
# Images painted on in Blender since: left alone, so nothing painted here is lost.
_held = set()


def _state(path):
    try:
        found = os.stat(path)
    except OSError:
        return None
    return (found.st_mtime_ns, found.st_size) if found.st_size else None


def _path(image):
    return os.path.normpath(bpy.path.abspath(image.filepath, library=image.library))


def linked_images():
    return [image for image in bpy.data.images if image.get(MARK) and image.source == "FILE" and image.filepath]


def _show_again():
    for window in bpy.context.window_manager.windows if bpy.context.window_manager else []:
        for area in window.screen.areas:
            if area.type in {"VIEW_3D", "IMAGE_EDITOR", "NODE_EDITOR", "PROPERTIES"}:
                area.tag_redraw()


def look_again():
    """Reads each linked picture whose file changed; how many were."""
    count = 0
    names = set()
    for image in linked_images():
        key = image.name_full
        names.add(key)
        state = _state(_path(image))
        if state is None:
            continue
        before = _looked.get(key)
        _looked[key] = state
        if key not in _read:
            # linked in a file just opened: read, in case it was painted since
            _read[key] = None
        # (looked at twice the same: whoever writes it is done)
        if state == _read[key] or state != before:
            continue
        if image.is_dirty:
            _held.add(key)
            continue
        if image.packed_file:
            image.unpack(method="REMOVE")
        image.reload()
        image.update_tag()
        _held.discard(key)
        _read[key] = state
        count += 1
    for kept in (_read, _looked):
        for gone in [key for key in kept if key not in names]:
            del kept[gone]
    _held.intersection_update(names)
    if count:
        _show_again()
    return count


def _tick():
    try:
        manager = bpy.context.window_manager
        on = manager is None or getattr(manager, "procraft_live_on", True)
        if on and not bpy.app.is_job_running("RENDER"):
            look_again()
    except Exception as error:  # a timer that raises is never called again
        print("ProCraft Live Link:", error)
    return EVERY


def mark(image, on=True):
    if on:
        image[MARK] = True
        _read[image.name_full] = _state(_path(image))
    elif MARK in image:
        del image[MARK]


def load(path, data=False):
    image = bpy.data.images.load(path, check_existing=True)
    if data:
        image.colorspace_settings.name = "Non-Color"
    if image.name_full in _read or not image.get(MARK):
        image.reload()
    mark(image)
    return image


def _shader(material):
    """The material's main shader and its nodes, made if it has none."""
    if not material.use_nodes:
        material.use_nodes = True
    tree = material.node_tree
    shader = next((n for n in tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
    if shader is None:
        shader = tree.nodes.new("ShaderNodeBsdfPrincipled")
        output = next((n for n in tree.nodes if n.type == "OUTPUT_MATERIAL"), None)
        if output is None:
            output = tree.nodes.new("ShaderNodeOutputMaterial")
            output.location = (300, 0)
        if not output.inputs["Surface"].is_linked:
            tree.links.new(shader.outputs[0], output.inputs["Surface"])
    return tree, shader


def put_on(material, image, into="Base Color", alpha=False):
    """`image` into the material's shader, in the picture node there now or a new one."""
    tree, shader = _shader(material)
    socket = shader.inputs[into]
    node = socket.links[0].from_node if socket.is_linked else None
    if into == "Normal":
        normal = node if node is not None and node.type == "NORMAL_MAP" else tree.nodes.new("ShaderNodeNormalMap")
        tree.links.new(normal.outputs[0], socket)
        socket = normal.inputs["Color"]
        node = socket.links[0].from_node if socket.is_linked else None
    if node is None or node.type != "TEX_IMAGE":
        node = tree.nodes.new("ShaderNodeTexImage")
        row = list(CHANNELS.values()).index(into)
        node.location = (shader.location.x - 620, shader.location.y - 280 * row)
        tree.links.new(node.outputs["Color"], socket)
    node.image = image
    if alpha and not shader.inputs["Alpha"].is_linked:
        tree.links.new(node.outputs["Alpha"], shader.inputs["Alpha"])
        if hasattr(material, "surface_render_method"):
            material.surface_render_method = "DITHERED"
        elif hasattr(material, "blend_method"):
            material.blend_method = "HASHED"
    tree.nodes.active = node
    return node


def _material_of(thing, name):
    material = thing.active_material
    if material is None:
        material = bpy.data.materials.new(name)
        if thing.material_slots:
            thing.active_material = material
        else:
            thing.data.materials.append(material)
    return material


def _takes_material(thing):
    return thing is not None and hasattr(thing.data, "materials")


class PROCRAFT_OT_link_picture(Operator):
    """Put the picture ProCraft keeps on the selected object, and update it as you paint"""

    bl_idname = "procraft.link_picture"
    bl_label = "Link Picture"
    bl_options = {"REGISTER", "UNDO"}

    filepath: StringProperty(subtype="FILE_PATH")
    filter_glob: StringProperty(default="*.png;*.webp;*.jpg;*.jpeg;*.tif;*.tiff", options={"HIDDEN"})
    alpha: BoolProperty(
        name="Transparency", description="Clear parts of the picture are clear on the object", default=False
    )

    def invoke(self, context, _event):
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        if not os.path.isfile(self.filepath):
            self.report({"ERROR"}, "Pick the picture ProCraft keeps (Actions > Share > Live Link)")
            return {"CANCELLED"}
        image = load(self.filepath)
        thing = context.object
        if _takes_material(thing):
            name = os.path.splitext(os.path.basename(self.filepath))[0]
            put_on(_material_of(thing, name), image, alpha=self.alpha)
            if hasattr(thing.data, "uv_layers") and not thing.data.uv_layers:
                self.report({"WARNING"}, "This object has no UVs yet: unwrap it to see the picture in place")
        else:
            self.report({"INFO"}, "Linked. Select a mesh and link again to put it on one")
        if context.area is not None and context.area.type == "IMAGE_EDITOR":
            context.space_data.image = image
        return {"FINISHED"}


class PROCRAFT_OT_link_model(Operator):
    """Put the textures ProCraft keeps for a 3D model on the selected objects' materials, by name"""

    bl_idname = "procraft.link_model"
    bl_label = "Link Model Textures"
    bl_options = {"REGISTER", "UNDO"}

    directory: StringProperty(subtype="DIR_PATH")

    def invoke(self, context, _event):
        context.window_manager.fileselect_add(self)
        return {"RUNNING_MODAL"}

    def execute(self, context):
        sets = {}
        for file in sorted(os.listdir(self.directory)) if os.path.isdir(self.directory) else []:
            stem, extension = os.path.splitext(file)
            name, _, channel = stem.rpartition("-")
            if extension.lower() == ".png" and name and channel.lower() in CHANNELS:
                sets.setdefault(name, {})[channel.lower()] = os.path.join(self.directory, file)
        if not sets:
            self.report({"ERROR"}, "No ProCraft textures in this folder")
            return {"CANCELLED"}
        things = [t for t in context.selected_objects if _takes_material(t)]
        if not things and _takes_material(context.object):
            things = [context.object]
        materials = {slot.material for t in things for slot in t.material_slots if slot.material}
        if not materials and len(things) == 1:
            materials = {_material_of(things[0], next(iter(sets)))}
        done = 0
        for material in materials:
            plain = material.name.split(".")[0]
            maps = sets.get(material.name) or sets.get(plain)
            if maps is None and len(sets) == 1 and len(materials) == 1:
                maps = next(iter(sets.values()))
            for channel, path in (maps or {}).items():
                put_on(material, load(path, data=channel != "color"), CHANNELS[channel])
                done += 1
        if not done:
            self.report({"ERROR"}, "No material here is named as one of the textures: " + ", ".join(sorted(sets)))
            return {"CANCELLED"}
        self.report({"INFO"}, f"{done} textures linked")
        return {"FINISHED"}


class PROCRAFT_OT_follow(Operator):
    """Update this image whenever its file changes, or no longer"""

    bl_idname = "procraft.follow"
    bl_label = "Follow Image"
    bl_options = {"REGISTER", "UNDO"}

    name: StringProperty()

    def execute(self, _context):
        image = bpy.data.images.get(self.name)
        if image is None:
            return {"CANCELLED"}
        mark(image, not image.get(MARK))
        return {"FINISHED"}


class PROCRAFT_OT_take_file(Operator):
    """Let go of what was painted on this image in Blender and show ProCraft's"""

    bl_idname = "procraft.take_file"
    bl_label = "Use ProCraft's"
    bl_options = {"REGISTER"}

    name: StringProperty()

    def execute(self, _context):
        image = bpy.data.images.get(self.name)
        if image is None:
            return {"CANCELLED"}
        image.reload()
        mark(image)
        _held.discard(image.name_full)
        return {"FINISHED"}


def _images_of(context):
    """The image shown, or those of the selected object's materials."""
    space = context.space_data
    if space is not None and space.type == "IMAGE_EDITOR":
        return [space.image] if space.image else []
    thing = context.object
    found = []
    for slot in thing.material_slots if thing else []:
        if slot.material and slot.material.node_tree:
            for node in slot.material.node_tree.nodes:
                if node.type == "TEX_IMAGE" and node.image and node.image not in found:
                    found.append(node.image)
    return found


class _ProCraftPanel:
    bl_label = "ProCraft"
    bl_category = "ProCraft"
    bl_region_type = "UI"

    def draw(self, context):
        layout = self.layout
        layout.prop(context.window_manager, "procraft_live_on", toggle=True, icon="FILE_REFRESH")
        column = layout.column(align=True)
        column.operator(PROCRAFT_OT_link_picture.bl_idname, icon="IMAGE_DATA")
        column.operator(PROCRAFT_OT_link_model.bl_idname, icon="MATERIAL")
        images = [image for image in _images_of(context) if image.source == "FILE"]
        if images:
            layout.label(text="Pictures here:")
        for image in images:
            row = layout.row(align=True)
            on = bool(image.get(MARK))
            row.operator(
                PROCRAFT_OT_follow.bl_idname, text=image.name, icon="LINKED" if on else "UNLINKED", depress=on
            ).name = image.name
            if on and _state(_path(image)) is None:
                layout.label(text="Its file isn't there", icon="ERROR")
            if on and image.name_full in _held:
                box = layout.box()
                box.label(text="Painted on in Blender: not updated", icon="INFO")
                box.operator(PROCRAFT_OT_take_file.bl_idname).name = image.name


class PROCRAFT_PT_view(_ProCraftPanel, Panel):
    bl_idname = "PROCRAFT_PT_view"
    bl_space_type = "VIEW_3D"


class PROCRAFT_PT_image(_ProCraftPanel, Panel):
    bl_idname = "PROCRAFT_PT_image"
    bl_space_type = "IMAGE_EDITOR"


CLASSES = (
    PROCRAFT_OT_link_picture,
    PROCRAFT_OT_link_model,
    PROCRAFT_OT_follow,
    PROCRAFT_OT_take_file,
    PROCRAFT_PT_view,
    PROCRAFT_PT_image,
)


@persistent
def _opened(_file):
    _read.clear()
    _looked.clear()
    _held.clear()


def register():
    for each in CLASSES:
        bpy.utils.register_class(each)
    bpy.types.WindowManager.procraft_live_on = BoolProperty(
        name="Live Update", description="Show linked pictures again as ProCraft writes them", default=True
    )
    bpy.app.handlers.load_post.append(_opened)
    bpy.app.timers.register(_tick, first_interval=EVERY, persistent=True)


def unregister():
    if bpy.app.timers.is_registered(_tick):
        bpy.app.timers.unregister(_tick)
    if _opened in bpy.app.handlers.load_post:
        bpy.app.handlers.load_post.remove(_opened)
    del bpy.types.WindowManager.procraft_live_on
    for each in reversed(CLASSES):
        bpy.utils.unregister_class(each)
