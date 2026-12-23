use anyhow::Result;
use byteorder::{LittleEndian, ReadBytesExt};
use clap::Parser;
use fe3_utils::*;
use std::io::Read;
use std::io::SeekFrom;
use std::io::Write;
use std::{fs::File, io::Seek};

#[derive(Debug, Parser)]
struct Args {
    #[arg(short, long)]
    chapter: u64,
}

fn main() -> Result<()> {
    let args = Args::parse();

    let mut rom = File::open("baserom.sfc")?;

    let chapter_id = args.chapter;
    rom.seek(SeekFrom::Start(cpu_to_prg(0x848c15 + chapter_id)))?;
    let level_id = rom.read_u8()? as u64;

    let metatile = generate_metatiles(&mut rom, level_id)?;
    let tilemap = generate_tilemap(&mut rom, level_id)?;

    metatile.save("tileset.png")?;

    // chapter units
    rom.seek(SeekFrom::Start(cpu_to_prg(0x888000 + level_id * 2)))?;
    let units_offset = rom.read_u16::<LittleEndian>()? as u64;
    let units_offset = units_offset + 0x880000;
    rom.seek(SeekFrom::Start(cpu_to_prg(units_offset)))?;

    let mut units = get_units(&mut rom)?;

    // other units
    rom.seek(SeekFrom::Start(cpu_to_prg(0x898000 + level_id * 2)))?;
    let units_offset = rom.read_u16::<LittleEndian>()? as u64;
    let units_offset = units_offset + 0x890000;
    rom.seek(SeekFrom::Start(cpu_to_prg(units_offset)))?;

    let mut other_units = get_units(&mut rom)?;

    units.append(&mut other_units);

    // unknown
    rom.seek(SeekFrom::Start(cpu_to_prg(0x89C45C + level_id * 2)))?;
    let positions_offset = rom.read_u16::<LittleEndian>()? as u64;
    let positions_offset = positions_offset + 0x890000;
    rom.seek(SeekFrom::Start(cpu_to_prg(positions_offset)))?;

    let count = rom.read_u8()? as usize;
    for id in 0..count {
        let y = rom.read_u8()? as u32;
        let x = rom.read_u8()? as u32;
        units.push((UNKNOWN_NAMES[id], x, y));
    }

    let mut buildings = vec![];

    rom.seek(SeekFrom::Start(cpu_to_prg(0x8C9179)))?;
    for _ in 0..239 {
        let chapter = rom.read_u8()? as u64;
        if chapter == level_id {
            let who = rom.read_u8()? as usize;
            let who = if who == 0xff { "EVERYONE" } else { NAMES[who] };
            let x = rom.read_u8()? as u64;
            let y = rom.read_u8()? as u64;
            let restrictions = rom.read_u8()? as usize;
            let restrictions = if restrictions == 0xff {
                "NONE"
            } else {
                RESTRICTIONS[restrictions]
            };
            let kind = rom.read_u8()? as usize;
            let kind = KINDS[kind];
            rom.seek_relative(4)?;

            buildings.push((who, x, y, restrictions, kind));
        } else {
            rom.seek_relative(9)?;
        }
    }

    let height = metatile.height();
    let tile_count = height / 16;

    let nextlayerid = if units.len() > 0 { 3 } else { 2 };
    let nextobjectid = units.len() + buildings.len() + 2;

    let mut map = File::create("map.tmx")?;
    writeln!(
        map,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.10" tiledversion="1.12.2" orientation="orthogonal" renderorder="right-down" width="32" height="32" tilewidth="16" tileheight="16" infinite="0" nextlayerid="{nextlayerid}" nextobjectid="{nextobjectid}">
    <tileset firstgid="1" name="map1" tilewidth="16" tileheight="16" tilecount="{tile_count}" columns="1">
        <image source="tileset.png" width="16" height="{height}"/>
    </tileset>
    <layer id="1" name="Tile Layer 1" width="32" height="32">
        <data encoding="csv">"#
    )?;

    let s = tilemap
        .iter()
        .map(|x| format!("{}", x + 1))
        .collect::<Vec<_>>()
        .chunks_exact(32)
        .map(|z| z.join(","))
        .collect::<Vec<_>>()
        .join(",\n");
    writeln!(map, "{s}")?;

    writeln!(
        map,
        r#"        </data>
    </layer>"#
    )?;

    if units.len() > 0 || buildings.len() > 0 {
        writeln!(map, r#"    <objectgroup id="2" name="Object Layer 1">"#)?;
        for (id, unit) in units.iter().enumerate() {
            writeln!(
                map,
                r#"        <object id="{}" name="{}" x="{}" y="{}">
            <point/>
        </object>"#,
                id + 2,
                unit.0,
                unit.1 * 16 + 8,
                unit.2 * 16 + 8
            )?;
        }
        for (id, building) in buildings.iter().enumerate() {
            writeln!(
                map,
                r#"        <object id="{}" name="{}" x="{}" y="{}">
            <properties>
                <property name="who" value="{}"/>
                <property name="restrictions" value="{}"/>
            </properties>
            <point/>
        </object>"#,
                id + 2 + units.len(),
                building.4,
                building.1 * 16 + 8,
                building.2 * 16 + 8,
                building.0,
                building.3
            )?;
        }
        writeln!(map, "    </objectgroup>")?;
    }

    writeln!(map, "</map>")?;

    Ok(())
}

fn get_units<R: Read + Seek>(rom: &mut R) -> Result<Vec<(&'static str, u32, u32)>> {
    let mut units = vec![];

    loop {
        let unit_id = rom.read_u8()?;
        if unit_id == 0xff {
            break;
        }

        rom.seek_relative(3)?;
        let y = rom.read_u8()? as u32;
        let x = rom.read_u8()? as u32;
        rom.seek_relative(13)?;

        let name = NAMES[unit_id as usize];

        units.push((name.into(), x, y));
    }

    Ok(units)
}

const KINDS: [&'static str; 9] = [
    "HOUSE",
    "SHOP",
    "ARENA",
    "VILLAGE",
    "THRONE",
    "UNKNOWN BUILDING",
    "UNKNOWN BUILDING",
    "UNKNOWN BUILDING",
    "SECRET SHOP",
];

const RESTRICTIONS: [&'static str; 19] = [
    "TOOL SHOP",
    "HAS STAR OR LIGHT ORB",
    "UNKNOWN",
    "UNKNOWN",
    "HAS MEMBER CARD",
    "UNKNOWN",
    "UNKNOWN",
    "UNKNOWN",
    "UNKNOWN",
    "UNKNOWN",
    "UNKNOWN",
    "HAS 5 ORBS",
    "UNKNOWN",
    "UNKNOWN",
    "UNKNOWN",
    "UNKNOWN",
    "UNKNOWN",
    "UNKNOWN",
    "SISTERS PERSUADED",
];

const UNKNOWN_NAMES: [&'static str; 15] = [
    "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
];

const NAMES: [&'static str; 172] = [
    "MARTH",
    "CAEDA",
    "JAGEN",
    "CAIN",
    "ABEL",
    "DRAUG",
    "GORDIN",
    "RICKARD",
    "WRYS",
    "BORD",
    "CORD",
    "BARST",
    "CASTOR",
    "OGMA",
    "DARROS",
    "JULIAN",
    "LENA",
    "MERRIC",
    "NAVARRE",
    "HARDIN",
    "WOLF",
    "SEDGAR",
    "ROSHEA",
    "VYLAND",
    "BANTU",
    "CAESAR",
    "RADD",
    "MIDIA",
    "CATRIA",
    "MARIA",
    "MINERVA",
    "LINDE",
    "JEORGE",
    "DOLPH",
    "MACELLAN",
    "TOMAS",
    "BOAH",
    "ARRAN",
    "SAMSON",
    "BECK",
    "XANE",
    "WENDELL",
    "EST",
    "ASTRAM",
    "MATTHIS",
    "ROGER",
    "JAKE",
    "PALLA",
    "TIKI",
    "LORENZ",
    "ELICE",
    "GOTOH",
    "RICKARD_ENEMY",
    "JEORGE_ENEMY",
    "NAVARRE_ENEMY",
    "MATTHIS_ENEMY",
    "SHEENA_ENEMY",
    "SAMSON_ENEMY",
    "UNKNOWN_3A",
    "UNKNOWN_3B",
    "MINERVA_ENEMY",
    "UNKNOWN_3D",
    "ASTRAM_ENEMY",
    "PALLA_ENEMY",
    "CATRIA_ENEMY",
    "EST_ENEMY",
    "UNKNOWN_42",
    "TIKI_DRAGON",
    "UNKNOWN_44",
    "ENEMY",
    "GHARNEF",
    "BOSS_47",
    "BOSS_48",
    "MICHALIS",
    "BOSS_4A",
    "EVENT_4B",
    "EVENT_4C",
    "EVENT_4D",
    "EVENT_4E",
    "EVENT_4F",
    "EVENT_50",
    "EVENT_51",
    "EVENT_52",
    "EVENT_53",
    "EVENT_54",
    "EVENT_55",
    "EVENT_56",
    "EVENT_57",
    "EVENT_58",
    "EVENT_59",
    "BOSS_MEDEUS",
    "BOSS_5B",
    "EVENT_5C",
    "EVENT_5D",
    "EVENT_5E",
    "EVENT_5F",
    "EVENT_60",
    "EVENT_61",
    "EVENT_62",
    "EVENT_63",
    "EVENT_64",
    "EVENT_65",
    "EVENT_66",
    "EVENT_67",
    "EVENT_68",
    "EVENT_69",
    "EVENT_6A",
    "CAMUS",
    "CECIL",
    "LUKE",
    "RODERICK",
    "RYAN",
    "WARREN",
    "EVENT_71",
    "EVENT_72",
    "YULIYA",
    "JUBELO",
    "SIRIUS",
    "EVENT_76",
    "MARISHA",
    "EVENT_78",
    "SAMUEL",
    "EVENT_7A",
    "PHINA",
    "EVENT_7C",
    "EVENT_7D",
    "EVENT_7E",
    "EVENT_7F",
    "SHEENA",
    "MARTH_BOOK2",
    "ARRAN_BOOK2",
    "GORDIN_BOOK2",
    "DRAUG_BOOK2",
    "LINDE_BOOK2",
    "MATTHIS_BOOK2",
    "JULIAN_BOOK2",
    "CATRIA_BOOK2",
    "OGMA_BOOK2",
    "CASTOR_BOOK2",
    "RICKARD_BOOK2",
    "JEORGE_BOOK2",
    "WENDELL_BOOK2",
    "NAVARRE_BOOK2",
    "ASTRAM_BOOK2",
    "CAEDA_BOOK2",
    "CAIN_BOOK2",
    "BANTU_BOOK2",
    "UNKNOWN_93",
    "MERRIC_BOOK2",
    "ARLEN",
    "MINERVA_BOOK2",
    "XANE_BOOK2",
    "TIKI_BOOK2",
    "ABEL_BOOK2",
    "UNKNOWN_9A",
    "SAMSON_BOOK2",
    "EVENT_9C",
    "VYLAND_BOOK2",
    "ROSHEA_BOOK2",
    "EVENT_9F",
    "MEDEA_BOOK2",
    "EVENT_A1",
    "EVENT_A2",
    "EVENT_A3",
    "EVENT_A4",
    "EVENT_A5",
    "EVENT_A6",
    "NYNA",
    "MARIA_BOOK2",
    "ELICE_BOOK2",
    "LENA_BOOK2",
    "PALLA_BOOK2",
];
