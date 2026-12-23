use byteorder::LittleEndian;
use byteorder::ReadBytesExt;
use image::imageops::crop_imm;
use image::imageops::overlay;
use image::{DynamicImage, GrayImage, Luma, Rgb, RgbImage};
use std::io;
use std::io::Cursor;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;

const META_TILE_SIZE: u32 = 16;
const TILE_SIZE: u32 = 8;

pub fn generate_tileset(tileset: &Vec<u8>) -> GrayImage {
    let mut image = GrayImage::new(8, tileset.len() as u32 / 4);

    for (tile, data) in tileset.chunks_exact(32).enumerate() {
        for y in 0..8 {
            let plane1 = data[y * 2];
            let plane2 = data[y * 2 + 1];
            let plane3 = data[y * 2 + 16];
            let plane4 = data[y * 2 + 17];
            for x in 0..8 {
                let bit1 = (plane1 >> (7 - x)) & 1;
                let bit2 = (plane2 >> (7 - x)) & 1;
                let bit3 = (plane3 >> (7 - x)) & 1;
                let bit4 = (plane4 >> (7 - x)) & 1;
                let index = bit1 + bit2 * 2 + bit3 * 4 + bit4 * 8;
                image.put_pixel(x as u32, (tile * 8 + y) as u32, Luma([index]));
            }
        }
    }

    image
}

pub fn generate_palette(data: &[u8]) -> Vec<Rgb<u8>> {
    let mut colours = vec![];
    for colour in data.chunks_exact(2) {
        let c = ((colour[1] as u16) << 8) + (colour[0] as u16);
        //assert_eq!(c & 0x8000, 0);

        let r = ((c & 0b11111) << 3) as u8;
        let g = (((c >> 5) & 0b11111) << 3) as u8;
        let b = (((c >> 10) & 0b11111) << 3) as u8;
        colours.push(Rgb([r, g, b]));
    }

    colours
}

pub fn generate_image(
    tileset: &Vec<u8>,
    tilemap: &Vec<u8>,
    metatiles: &Vec<u8>,
    palette: &[u8],
) -> io::Result<RgbImage> {
    let metatiles = generate_metatiles_impl(&tileset, &metatiles, &palette)?;

    let (w, h) = (32, 32);

    let mut map = RgbImage::new(w * META_TILE_SIZE, h * META_TILE_SIZE);

    let mut tilemap = Cursor::new(tilemap);
    for y in 0..h {
        for x in 0..w {
            let meta_tile_id = tilemap.read_u16::<LittleEndian>()? as u32;

            let tile_img = crop_imm(
                &metatiles,
                0,
                meta_tile_id * META_TILE_SIZE,
                META_TILE_SIZE,
                META_TILE_SIZE,
            )
            .to_image();

            overlay(
                &mut map,
                &tile_img,
                (x * META_TILE_SIZE) as i64,
                (y * META_TILE_SIZE) as i64,
            );
        }
    }

    Ok(map)
}

pub fn generate_tilemap<R: Read + Seek>(rom: &mut R, id: u64) -> io::Result<Vec<u16>> {
    Ok(retrieve_tilemap(rom, id)?
        .chunks_exact(2)
        .map(|mut x| x.read_u16::<LittleEndian>().unwrap())
        .collect::<Vec<_>>())
}

pub fn generate_metatiles<R: Read + Seek>(rom: &mut R, level_id: u64) -> io::Result<RgbImage> {
    rom.seek(SeekFrom::Start(cpu_to_prg(
        CHAPTERS_INFORMATION + level_id * 8,
    )))?;

    let id_1 = rom.read_u8()? as u64;
    let id_2 = rom.read_u8()? as u64;
    let meta_tiles = retrieve_metatiles(rom, id_1)?;

    let tileset = retrieve_tileset(rom, id_1)?;
    let palette = retrieve_palette(rom, id_2)?;

    generate_metatiles_impl(&tileset, &meta_tiles, &palette)
}

fn generate_metatiles_impl(
    tileset: &Vec<u8>,
    metatiles: &Vec<u8>,
    palette: &[u8],
) -> io::Result<RgbImage> {
    let palette = generate_palette(&palette);
    let tileset = generate_tileset(&tileset);

    let pal = palette
        .iter()
        .map(|rgb| (rgb.0[0], rgb.0[1], rgb.0[2]))
        .collect::<Vec<_>>();

    let mut tilesets = vec![];
    for pal_id in 0..8 {
        let tileset_palette = tileset
            .clone()
            .expand_palette(&pal[(pal_id * 16)..(pal_id * 16 + 16)], None);
        let dyn_img = DynamicImage::ImageRgba8(tileset_palette);
        tilesets.push(dyn_img.to_rgb8());
    }

    let metatiles_len = metatiles.len();
    let mut metatiles = Cursor::new(metatiles);
    let mut meta_tileset = RgbImage::new(16, metatiles_len as u32 * 2);
    for y in 0..(metatiles_len / 8) {
        for i in 0..4 {
            let tile_metadata = metatiles.read_u16::<LittleEndian>()?;
            let tile_id = tile_metadata & 0x3ff;
            let palette_id = (tile_metadata >> 10) & 7;
            let ts = &tilesets[palette_id as usize];
            let tile_img =
                crop_imm(ts, 0, (tile_id as u32) * TILE_SIZE, TILE_SIZE, TILE_SIZE).to_image();
            let mut tile_img = DynamicImage::ImageRgb8(tile_img);
            if tile_metadata & 0x8000 > 0 {
                tile_img = tile_img.flipv();
            }
            if tile_metadata & 0x4000 > 0 {
                tile_img = tile_img.fliph();
            }
            overlay(
                &mut meta_tileset,
                &tile_img.to_rgb8(),
                (i % 2 * TILE_SIZE) as i64,
                (y as u32 * META_TILE_SIZE + i / 2 * TILE_SIZE) as i64,
            );
        }
    }

    Ok(meta_tileset)
}

pub fn retrieve_tileset<R: Read + Seek>(rom: &mut R, id: u64) -> io::Result<Vec<u8>> {
    rom.seek(SeekFrom::Start(cpu_to_prg(TILESETS)))?;
    rom.seek_relative(3 * id as i64)?;
    let tilesets_offset = rom.read_u24::<LittleEndian>()? as u64;
    let tilesets_offset = tilesets_offset + TILESETS_BANK;
    rom.seek(SeekFrom::Start(cpu_to_prg(tilesets_offset)))?;

    decompress(rom)
}

pub fn retrieve_tilemap<R: Read + Seek>(rom: &mut R, id: u64) -> io::Result<Vec<u8>> {
    rom.seek(SeekFrom::Start(cpu_to_prg(MAP_DATA + id * 3)))?;
    let tilemap_offset = rom.read_u24::<LittleEndian>()? as u64;
    let tilemap_offset = tilemap_offset + MAP_DATA_BANK;
    rom.seek(SeekFrom::Start(cpu_to_prg(tilemap_offset)))?;

    decompress(rom)
}

pub fn retrieve_metatiles<R: Read + Seek>(rom: &mut R, id: u64) -> io::Result<Vec<u8>> {
    rom.seek(SeekFrom::Start(cpu_to_prg(META_TILES)))?;
    rom.seek_relative(3 * id as i64)?;

    let meta_tiles_offset = rom.read_u24::<LittleEndian>()? as u64;
    let meta_tiles_offset = meta_tiles_offset + META_TILES_BANK;
    rom.seek(SeekFrom::Start(cpu_to_prg(meta_tiles_offset)))?;

    decompress(rom)
}

const PALETTE_SIZE: usize = 0x20;
pub fn retrieve_palette<R: Read + Seek>(
    rom: &mut R,
    id: u64,
) -> io::Result<[u8; PALETTE_SIZE * 16]> {
    rom.seek(SeekFrom::Start(cpu_to_prg(PALETTE)))?;
    rom.seek_relative(3 * id as i64)?;
    let palette_offset = rom.read_u24::<LittleEndian>()? as u64;
    let palette_offset = palette_offset + PALETTE_BANK;
    rom.seek(SeekFrom::Start(cpu_to_prg(palette_offset)))?;

    let mut palette = [0u8; PALETTE_SIZE * 16];
    rom.read(&mut palette)?;

    rom.seek(SeekFrom::Start(cpu_to_prg(0x95f800)))?;
    let mut new_pals = [0u8; PALETTE_SIZE * 3];
    rom.read(&mut new_pals)?;

    palette[(PALETTE_SIZE * 5)..(PALETTE_SIZE * 8)].copy_from_slice(&new_pals);

    rom.seek(SeekFrom::Start(cpu_to_prg(0x94d080)))?;
    let mut new_pal = [0u8; PALETTE_SIZE];
    rom.read(&mut new_pal)?;
    palette[..PALETTE_SIZE].copy_from_slice(&new_pal);

    let palette_6 = palette[(PALETTE_SIZE * 5)..(PALETTE_SIZE * 6)].to_vec();
    palette[(PALETTE_SIZE * 12)..(PALETTE_SIZE * 13)].copy_from_slice(&palette_6);

    let palette_7 = palette[(PALETTE_SIZE * 6)..(PALETTE_SIZE * 7)].to_vec();
    palette[(PALETTE_SIZE * 14)..(PALETTE_SIZE * 15)].copy_from_slice(&palette_7);

    let palette_8 = palette[(PALETTE_SIZE * 7)..(PALETTE_SIZE * 8)].to_vec();
    palette[(PALETTE_SIZE * 13)..(PALETTE_SIZE * 14)].copy_from_slice(&palette_8);

    let colour_hi = palette[6];
    let colour_lo = palette[7];

    for pal in [12, 13, 14] {
        palette[PALETTE_SIZE * pal + 15 * 2] = colour_hi;
        palette[PALETTE_SIZE * pal + 15 * 2 + 1] = colour_lo;
    }

    rom.seek(SeekFrom::Start(cpu_to_prg(0x94d000)))?;
    let mut new_pal = [0u8; PALETTE_SIZE];
    rom.read(&mut new_pal)?;
    palette[(PALETTE_SIZE * 8)..(PALETTE_SIZE * 9)].copy_from_slice(&new_pal);

    rom.seek(SeekFrom::Start(cpu_to_prg(0x94d020)))?;
    let mut new_pal = [0u8; PALETTE_SIZE];
    rom.read(&mut new_pal)?;
    palette[(PALETTE_SIZE * 11)..(PALETTE_SIZE * 12)].copy_from_slice(&new_pal);

    rom.seek(SeekFrom::Start(cpu_to_prg(0x94d060)))?;
    let mut new_pal = [0u8; PALETTE_SIZE];
    rom.read(&mut new_pal)?;
    palette[(PALETTE_SIZE * 15)..(PALETTE_SIZE * 16)].copy_from_slice(&new_pal);

    palette[0] = 0;
    palette[1] = 0;

    Ok(palette)
}

pub fn generate_map<R: Read + Seek>(rom: &mut R, level_id: u64) -> io::Result<RgbImage> {
    rom.seek(SeekFrom::Start(cpu_to_prg(
        CHAPTERS_INFORMATION + level_id * 8,
    )))?;

    let id_1 = rom.read_u8()? as u64;
    let id_2 = rom.read_u8()? as u64;

    let meta_tiles = retrieve_metatiles(rom, id_1)?;

    let tileset = retrieve_tileset(rom, id_1)?;

    let tilemap = retrieve_tilemap(rom, level_id)?;

    let palette = retrieve_palette(rom, id_2)?;

    let image = generate_image(&tileset, &tilemap, &meta_tiles, &palette)?;

    Ok(image)
}

pub const CHAPTERS_INFORMATION: u64 = 0x8a8000;
pub const MAP_DATA: u64 = 0x89cab1;
pub const MAP_DATA_BANK: u64 = 0xa40000;
pub const META_TILES: u64 = 0x89cb6e;
pub const META_TILES_BANK: u64 = 0xa20000;
pub const TILESETS: u64 = 0x89c9a3;
pub const TILESETS_BANK: u64 = 0x9d0000;
pub const PALETTE: u64 = 0x89c9eb;
pub const PALETTE_BANK: u64 = 0xcb0000;

pub fn cpu_to_prg(addr: u64) -> u64 {
    let bank = (addr >> 16) - 0x80;
    let mut addr = addr & 0xFFFF;
    let prg_bank = bank / 2;

    if bank % 2 == 0 {
        addr -= 0x8000;
    }

    return (prg_bank << 16) + addr;
}

pub fn decompress<R: Read + Seek>(reader: &mut R) -> io::Result<Vec<u8>> {
    let mut output = vec![];

    loop {
        let id = reader.read_u8()?;

        if id == 0xFF {
            break;
        }

        // aaac cccc
        // aaa = id
        // ccccc = byte counts
        // if aaa == 0b111
        // then 111a aacc
        // aaa = id
        // cc = 0b00cc'0000'0000 + following byte

        let cmd = id >> 5;
        let (cmd, count) = if cmd == 7 {
            let cmd = (id >> 2) & 0b111;
            let count_h = ((id as usize) & 0b11) << 8;
            let count = reader.read_u8()? as usize + 1 + count_h;

            (cmd, count)
        } else {
            (cmd, (id & 0x1f) as usize + 1)
        };

        match cmd {
            0x0 => {
                let mut buffer = vec![0u8; count];
                reader.read(&mut buffer)?;
                output.extend(buffer);
            }
            0x1 => {
                let copied_byte = reader.read_u8()?;
                let copied = vec![copied_byte; count];
                output.extend(copied);
            }
            0x2 => {
                let mut double = [0u8; 2];
                reader.read(&mut double)?;
                for i in 0..count {
                    output.push(double[i % 2]);
                }
            }
            0x3 => {
                let start = reader.read_u8()?;
                for i in 0..count {
                    output.push(start + i as u8);
                }
            }
            0x4 => {
                let lo = reader.read_u8()? as usize;
                let hi = reader.read_u8()? as usize;
                let starting_copy = lo + (hi << 8);

                for id in starting_copy..(starting_copy + count) {
                    output.push(output[id]);
                }
            }
            0x5 => {
                let lo = reader.read_u8()? as usize;
                let hi = reader.read_u8()? as usize;
                let starting_copy = lo + (hi << 8);

                for id in starting_copy..(starting_copy + count) {
                    let byte = output[id] ^ 0xFF;
                    output.push(byte);
                }
            }
            0x6 => {
                let back = reader.read_u8()?;
                let starting_copy = output.len() - (back as usize);

                for id in starting_copy..(starting_copy + count) {
                    output.push(output[id]);
                }
            }
            _ => unreachable!(),
        }
    }

    Ok(output)
}
