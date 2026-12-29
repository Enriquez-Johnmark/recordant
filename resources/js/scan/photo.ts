// A photo made ready to be a page (W15.5, D-252): upright, and no larger than
// A4 at 300 dpi, which is what we ask of a scanner (D-195).
const LONG_SIDE = 3508;
const SMALL_SIDE = 240;

function drawn(picture: ImageBitmap, longest: number): HTMLCanvasElement {
    const scale = Math.min(1, longest / Math.max(picture.width, picture.height));
    const canvas = document.createElement('canvas');
    canvas.width = Math.round(picture.width * scale);
    canvas.height = Math.round(picture.height * scale);
    const context = canvas.getContext('2d');
    if (!context) throw new Error('This phone cannot draw the photo.');
    context.imageSmoothingQuality = 'high';
    context.drawImage(picture, 0, 0, canvas.width, canvas.height);
    return canvas;
}

export async function pageOf(file: Blob): Promise<{ jpeg: ArrayBuffer; width: number; height: number; small: string }> {
    const picture = await createImageBitmap(file, { imageOrientation: 'from-image' });
    try {
        const canvas = drawn(picture, LONG_SIDE);
        const jpeg = await new Promise<Blob | null>((resolve) => { canvas.toBlob(resolve, 'image/jpeg', 0.85); });
        if (!jpeg) throw new Error('This phone cannot draw the photo.');
        return { jpeg: await jpeg.arrayBuffer(), width: canvas.width, height: canvas.height, small: drawn(picture, SMALL_SIDE).toDataURL('image/jpeg', 0.7) };
    } finally {
        picture.close();
    }
}
