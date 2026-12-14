#!/usr/bin/env python3
"""READ-1 (docs/arch/ADR-006-typed-game-structures.md §3.2): the typed views of the game's classes, generated from
`catalog/fields.csv` (tools/catalog/fields.py) and the hand overrides in `catalog/field-names.csv`.

Usage: python3 -I tools/gen/views_rs.py [--check]

Each crate in `CRATES` gets `src/views.rs` with one `sa_core::view!` per class it holds and an accessor per field
(`Field<T>`, `Bits`, `Array`, an embedded view, `Field<Option<View>>` for a pointer to a class with a view in
the crate or below it); flag words become `bitflags` types, the enums `field-names.csv` names become Rust enums
with an `Unknown(raw)` arm. A class lives in the crate that owns it (ADR-006 §3.2: its ports are methods of the
view there), so a class's base classes and the classes its pointers name are in the same crate or below; a base
class's pointer to a class of a higher crate is a plain pointer in the base view, and the derived view in that
crate has the typed accessor (`PlayerPed::player_data`, where `Ped::player_data` is a `GPtr`). `crates/sa-macros/src/view_types.rs`
lists every view's name: `#[hook]` counts a view argument as one i686 stack word, like the pointer it is.

`--check` fails when a generated file differs from what this script writes.
"""
import csv
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIELDS = ROOT / 'catalog' / 'fields.csv'
NAMES = ROOT / 'catalog' / 'field-names.csv'
# classes gta-reversed does not declare (so fields.py cannot compile them), laid out by hand from the original's code
EXTRA = ROOT / 'catalog' / 'fields-extra.csv'
GR = ROOT / 're' / 'gta-reversed' / 'source'
if not GR.exists():
    GR = Path(str(ROOT).split('/.claude/worktrees/')[0]) / 're' / 'gta-reversed' / 'source'

# the classes each crate holds, lowest crate first (the ports moved to typed views so far): a class lives in the
# crate that owns it (its ports are inherent methods there), a base or embedded class without ports of its own in
# the lowest crate that uses it
CRATES = {
    'sa-core': ['RwV2d', 'CVector2D', 'RwV3d', 'CVector', 'CSimpleTransform', 'CMatrix', 'CMatrixLink', 'CPlaceable', 'CEntity::CEntityInfo',
                'CEntity', 'CPhysical', 'FixedVector<short,8.000000e+00>', 'CRect',
                'RwLLLink', 'RwLinkList', 'RwObject', 'RwObjectHasFrame', 'RwMatrixTag', 'RwSphere', 'RwRGBA',
                'RwSurfaceProperties', 'RwRaster', 'RwTexDictionary', 'RwTexture', 'RpMaterial', 'RpMaterialList',
                'RpMesh', 'RpMeshHeader', 'RpTriangle', 'RpMorphTarget', 'RpGeometry', 'RwFrame', 'RpInterpolator',
                'RpAtomic', 'RpClump', 'CSimpleVariablesSaveStructure', 'COctTree', 'COctTreeBase', 'CReference',
                'CObjectSaveStructure'],
    'sa-rwcore': ['RwGlobals', 'RwDevice', 'rwStreamCamera', 'RwMatrixTolerance', 'rwMatrixGlobals', 'rwErrorModule', 'RwStreamMemory', 'RwStreamCustom', 'RwStream', 'RwMemory', 'RwChunkHeaderInfo', 'RwPluginRegistry', 'RwPluginRegEntry', 'RwFreeList', 'RwRGBAReal', 'RwBBox', 'RwPlane',
                  'RwFrustumPlane', 'RwCamera', 'RpLight', 'RpSector', 'RpPlaneSector', 'RpWorldSector', 'RpWorld',
                  'RpTie', 'RpLightTie', 'rwFrameList', 'RxRenderStateVector', 'rwPipeGlobals', 'RpLightChunkInfo',
                  'rpClumpGlobals', 'rpClumpObjectExt', 'rpWorldObjGlobals', 'rpWorldObjExt', 'rpGeometryList',
                  'rpWorldGlobals', 'rpWorldListEntry', 'rpCameraWorldExt', 'rpClumpWorldExt',
                  'rwRasterGlobals', 'rwD3D9RasterExt', 'rwTextureGlobals', 'RwRect', 'RwImage', 'rwD3D9PixelFormat', 'rxD3D9VideoMemoryRaster', 'rpTextureChunkInfo', 'rwD3D9Palette', 'ddsHeader', 'dxtColourBlock', 'dxt3AlphaBlock', 'dxt5AlphaBlock', 'rwImageFormat', 'rwImageGlobals', 'rwD3D9FormatInfo', 'd3dDisplayMode', 'rxD3D9DisplayMode', 'rwD3D9AdapterInformation', 'd3dCaps9', 'd3dPresentParameters', 'rxD3D9VertexStream', 'rxD3D9ResEntryHeader', 'rxD3D9VertexDeclarationItem', 'rxD3D9LightCacheEntry', 'd3dMatrix', 'd3dColorValue', 'd3dVector', 'd3dLight9', 'rwD3D9LightExt', 'd3dMaterial9', 'rwD3D9StageState', 'rwD3D9StrideEntry', 'rwD3D9FreeVBlock', 'rwD3D9CreatedVB', 'rwD3D9DynamicVB', 'rwPalQuantStats', 'rwPalQuantNode', 'rwPalQuantBox', 'rwPalQuant', 'rwIm2DVertex', 'rwResEntry', 'rxD3D9InstanceData', 'rpSkin', 'rpHAnimHierarchy', 'rxPipelineNode', 'rxPipelineNodeParam', 'rxD3D9VertexShaderCallbacks', 'rxD3D9SkinInstanceNodeData', 'd3dVertexElement9', 'rwResourcesGlobals', 'rpMeshGlobals', 'rwFreeListBlock', 'rwResourcesArena', 'rwResourcesArenaBlock', 'rpHAnimNodeInfo', 'rxPipeline', 'rpSkinBoneRLE', 'rwMatrixWeights', 'rpBuildMesh', 'RpBuildMeshTriangle', 'rpTriStrip',
        'rpTriStripNode', 'rpTriStripEdge', 'rpTriStripGroup', 'rwSList', 'RtDictSchema', 'RtDict', 'RtAnimAnimation',
        'RtAnimInterpolator', 'RpUVAnimCustomData', 'rpUVAnimMaterialExt', 'RpUVAnimKeyFrame', 'RpUVAnimParamKeyFrameData', 'rpD3D9VertexShaderDescriptor', 'rpD3D9VertexShaderDispatchDescriptor', 'MatFXData', 'MatFXEffectSlot', 'MatFXBumpMapData', 'MatFXEnvMapData', 'MatFXDualData', 'MatFXUVTransformData', 'RxNodeDefinition', 'RxHeap', 'rxHeapSuperBlockDescriptor', 'rxHeapBlockHeader', 'rxHeapFreeBlock', 'RtAnimInterpolatorInfo', 'RtAnimKeyFrameHeader', 'RtAnimInterpFrameHeader', 'RpHAnimFrameExtension', 'RpMaterialChunkInfo', 'RxPacket', 'RxCluster', 'RxD3D9InstanceNodeData'],
    'sa-stream': ['CBox', 'CBoundingBox', 'CSphere', 'CColSurface', 'CColSphere', 'CColBox', 'CColLine', 'CColTriangle',
                  'CCollisionData', 'CColModel', 'CBaseModelInfo', 'CClumpModelInfo', 'CAtomicModelInfo',
                  'CDamageAtomicModelInfo', 'CLodAtomicModelInfo', 'CTimeInfo', 'CTimeModelInfo', 'CLodTimeModelInfo',
                  'CWeaponModelInfo', 'CPedModelInfo', 'UpgradePosnDesc', 'CVehicleModelInfo::CVehicleStructure',
                  'CVehicleModelInfo', 'CVehicleModelInfo::CLinkedUpgradeList', 'RwObjectNameIdAssocation', 'CFileCarGenerator', 'CFileObjectInstance', 'CStuntJump', 'ColHelpers::FileHeader::FileInfo', 'ColHelpers::FileHeader', 'ColHelpers::TSurface', 'ColHelpers::TBox', 'ColHelpers::V1::TSphere', 'ColHelpers::V1::TFace', 'ColHelpers::V2::TFace', 'ColHelpers::V2::TBounds', 'ColHelpers::V2::Header', 'ColHelpers::V3::Header', 'C2dEffectBase', 'C2dEffect', 'tEffectLight', 'tEffectParticle', 'tEffectPedAttractor', 'tEffectEnEx', 'tEffectRoadsign', 'tEffectSlotMachineWheel', 'tEffectCoverPoint', 'tEffectEscalator', 'tEffectInterior', 'IplDef', 'ColDef', 'TxdDef', 'CStreamingInfo', 'tStreamingFileDesc'],
    'sa-input': ['CPad'],
    'sa-world': ['CWeapon', 'CWeaponInfo', 'CPed', 'CVehicle', 'CObject', 'CPickup', 'CColPoint', 'CGarage', 'CStoredCar',
                 'CHandObject', 'CCutsceneObject', 'CDummy', 'CDummyObject', 'CObjectData', 'CRope',
                 'CNodeAddress', 'CCarPathLinkAddress', 'CAutoPilot'],
    'sa-pop': ['CPtrNode', 'FixedVector2D<short,8.000000e+00>', 'FixedVector2D<signedchar,1.000000e+02>', 'CPathNode',
               'CCarPathLink', 'CPathIntersectionInfo', 'CNodesSwitchedOnOrOff', 'CPathFind', 'CCarGenerator',
               'CAccident', 'CAccidentManager', 'CGangInfo', 'CZoneInfo'],
    'sa-anim': ['CAnimBlock', 'CAnimBlendHierarchy', 'CAnimBlendAssociation', 'CAnimBlendAssocGroup',
                'CAnimBlendLink', 'CAnimBlendNode', 'CAnimBlendSequence', 'CAnimBlendStaticAssociation',
                'AnimBlendFrameData', 'CAnimBlendClumpData', 'RpHAnimBlendInterpFrame', 'KeyFrame', 'KeyFrameTrans',
                'KeyFrameCompressed', 'KeyFrameTransCompressed', 'AnimAssocDefinition', 'sVehAnimGroupGeneralTiming',
                'sVehAnimGroupInOutTiming', 'CVehicleAnimGroup', 'ListItem_c<BoneNode_c>', 'TList_c<BoneNode_c>',
                'BoneNode_c', 'BoneNodeManager_c', 'BoneInfo_t', 'ListItem_c<IKChain_c>', 'TList_c<IKChain_c>',
                'IKChain_c', 'IKChainManager_c', 'CPedIK', 'tCutsceneParticleEffect'],
    'sa-ped': ['CAESound', 'CAEAudioEntity', 'CAEPoliceScannerAudioEntity', 'CCopPed', 'CPlayerPed', 'CPlayerInfo',
               'CPlayerPedData', 'CWanted', 'CCrimeBeingQd'],
    'sa-ai': ['CTask', 'CTaskSimple', 'CTaskComplex', 'CTaskTimer', 'CEvent', 'CEventEditableResponse', 'CEventGroup',
              'CEventHandlerHistory', 'CEventHandler', 'CTaskManager', 'CPedIntelligence', 'CPedDamageResponse',
              'CEventDamage', 'CMeleeInfo', 'CTaskSimpleBeHit', 'CTaskSimpleBeHitWhileMoving', 'CTaskComplexHitPedWithCar',
              'CTaskSimpleHurtPedWithCar', 'CTaskSimpleGoTo', 'CEventScriptCommand', 'CTaskSimpleFight', 'CTaskSimpleClimb',
              'CTaskSimpleUseGun',
              'CAttractorScanner', 'CCollisionEventScanner', 'CConversationForPed', 'CConversationNode',
              'CCoverPoint', 'CDecision', 'CDecisionMaker', 'CEntityScanner', 'CEntitySeekPosCalculator',
              'CEntitySeekPosCalculatorRadiusAngleOffset', 'CEventAcquaintancePed', 'CEventAcquaintancePedHate',
              'CEventAcquaintancePedHateBadlyLit', 'CEventAreaCodes', 'CEventAttractor', 'CEventBuildingCollision',
              'CEventCopCarBeingStolen', 'CEventDanger', 'CEventDeadPed', 'CEventDeath',
              'CEventDontJoinPlayerGroup', 'CEventEscalator', 'CEventFireNearby', 'CEventGroupEvent',
              'CEventGunAimedAt', 'CEventGunShot', 'CEventGunShotWhizzedBy', 'CEventHealthLow',
              'CEventHealthReallyLow', 'CEventHitByWaterCannon', 'CEventInAir', 'CEventInteriorUseInfo',
              'CEventKnockOffBike', 'CEventLeaderEnteredCarAsDriver', 'CEventLeaderExitedCarAsDriver',
              'CEventLeanOnVehicle', 'CEventLowAngerAtPlayer', 'CEventObjectCollision', 'CEventOnFire',
              'CEventPassObject', 'CEventPedCollisionWithPed', 'CEventPedCollisionWithPlayer', 'CEventPedToFlee',
              'CEventPlayerCollisionWithPed', 'CEventPlayerCommandToGroup', 'CEventPlayerCommandToGroupAttack',
              'CEventPotentialWalkIntoFire', 'CEventPotentialWalkIntoObject', 'CEventPotentialWalkIntoPed',
              'CEventPotentialWalkIntoVehicle', 'CEventScanner', 'CEventScriptedAttractor', 'CEventSeenCop',
              'CEventSexyVehicle', 'CEventSpecial', 'CEventStuckInAir', 'CEventVehicleCollision',
              'CEventVehicleDamage', 'CEventVehicleDamageWeapon', 'CEventVehicleDied', 'CEventVehicleHitAndRun',
              'CEventVehicleOnFire', 'CEventVehicleThreat', 'CMentalState', 'CPedAttractor', 'CPedAttractorManager',
              'CPedGroup', 'CPedGroupDefaultTaskAllocator', 'CPedGroupDefaultTaskAllocatorChat',
              'CPedGroupDefaultTaskAllocatorFollowAnyMeans', 'CPedGroupDefaultTaskAllocatorFollowLimited',
              'CPedGroupDefaultTaskAllocatorRandom', 'CPedGroupDefaultTaskAllocatorSitInLeaderCar',
              'CPedGroupDefaultTaskAllocatorStandStill', 'CPedGroupMembership', 'CPedList', 'CPointList',
              'CTaskAllocator', 'CTaskAllocatorKillThreatsBasic', 'CTaskAllocatorKillThreatsDriveby',
              'CTaskComplexArrestPed', 'CTaskComplexAvoidOtherPedWhileWandering', 'CTaskComplexWander',
              'CTaskComplexWanderCop', 'CTaskComplexBeCop', 'CTaskComplexBeInCouple', 'CTaskComplexBeInGroup',
              'CTaskComplexCarDrive', 'CTaskComplexCarDriveMission', 'CTaskComplexCarSlowBeDraggedOut',
              'CTaskComplexChat', 'CTaskComplexCopInCar', 'CTaskComplexDestroyCarArmed',
              'CTaskComplexDestroyCarMelee', 'CTaskComplexDie', 'CTaskComplexDieInCar', 'CTaskComplexDriveToPoint',
              'CTaskComplexEnterCar', 'CTaskComplexEnterCarAsDriver', 'CTaskComplexEvasiveCower',
              'CTaskComplexEvasiveStep', 'CTaskComplexFacial', 'CTaskComplexFallAndGetUp',
              'CTaskComplexFallToDeath', 'CTaskComplexFollowLeaderInFormation', 'CTaskComplexFollowNodeRoute',
              'CTaskComplexFollowPedFootsteps', 'CTaskComplexGangFollower', 'CTaskComplexGangJoinRespond',
              'CTaskComplexGoPickUpEntity', 'CTaskComplexGoToAttractor', 'CTaskComplexGoToCarDoorAndStandStill',
              'CTaskComplexGoToPointAndStandStill', 'CTaskComplexGoToPointAndStandStillTimed',
              'CTaskComplexGoToPointAnyMeans', 'CTaskComplexGotoDoorAndOpen', 'CTaskComplexInAirAndLand',
              'CTaskComplexLeaveCar', 'CTaskComplexMedicTreatInjuredPed', 'CTaskComplexObserveTrafficLights',
              'CTaskComplexObserveTrafficLightsAndAchieveHeading', 'CTaskComplexPartner', 'CTaskComplexPartnerChat',
              'CTaskComplexPartnerDeal', 'CTaskComplexSequence', 'CTaskComplexSmartFleeEntity',
              'CTaskComplexSunbathe', 'CTaskComplexTrackEntity', 'CTaskComplexTreatAccident',
              'CTaskComplexTurnToFaceEntityOrCoord', 'CTaskComplexUseMobilePhone', 'CTaskComplexUseSwatRope',
              'CTaskComplexWalkRoundCar', 'CTaskComplexWalkRoundFire', 'CTaskComplexWalkRoundObject',
              'CTaskComplexWanderGang', 'CTaskComplexWanderStandard', 'CTaskGangHasslePed',
              'CTaskGangHassleVehicle', 'CTaskGoToVehicleAndLean', 'CTaskLeanOnVehicle',
              'CTaskSimpleAchieveHeading', 'CTaskSimpleAnim', 'CTaskSimpleArrestPed', 'CTaskSimpleCarDrive',
              'CTaskSimpleCarDriveTimed', 'CTaskSimpleCarGetIn', 'CTaskSimpleCarSetPedInAsDriver',
              'CTaskSimpleCarSetPedInAsPassenger', 'CTaskSimpleCarSetPedOut', 'CTaskSimpleCarSlowDragPedOut',
              'CTaskSimpleCarWaitToSlowDown', 'CTaskSimpleChoking', 'CTaskSimpleCreateCarAndGetIn',
              'CTaskSimpleDead', 'CTaskSimpleDie', 'CTaskSimpleDieInCar', 'CTaskSimpleDuck',
              'CTaskSimpleEvasiveStep', 'CTaskSimpleFacial', 'CTaskSimpleFall', 'CTaskSimpleFightingControl',
              'CTaskSimpleGangDriveBy', 'CTaskSimpleGetUp', 'CTaskSimpleGiveCPR', 'CTaskSimpleGoToPoint',
              'CTaskSimpleGoToPointFine', 'CTaskSimpleHoldEntity', 'CTaskSimpleIKChain', 'CTaskSimpleIKLookAt',
              'CTaskSimpleIKManager', 'CTaskSimpleIKPointArm', 'CTaskSimpleInAir', 'CTaskSimpleJetPack',
              'CTaskSimpleLand', 'CTaskSimplePlayHandSignalAnim', 'CTaskSimplePlayerOnFoot',
              'CTaskSimpleRunNamedAnim', 'CTaskSimpleStandStill', 'CTaskSimpleStealthKill', 'CTaskSimpleSwim',
              'CTaskSimpleThrowControl', 'CTaskSimpleThrowProjectile', 'CTaskSimpleTogglePedThreatScanner',
              'CTaskSimpleTriggerLookAt', 'CTaskSimpleWaitUntilPedIsOutCar',
              'CEventGlobalGroup', 'CEventPool', 'CEventSoundQuiet', 'CEventVehicleDamageCollision',
              'CInterestingEvents', 'CPedShelterAttractor', 'CTaskAllocatorAttack',
              'CTaskAllocatorKillOnFoot', 'CTaskAllocatorKillThreatsBasicRandomGroup',
              'CTaskAllocatorPlayerCommandAttack', 'CTaskAllocatorPool', 'CTaskComplexCarDriveWander',
              'CTaskComplexCarSlowBeDraggedOutAndStandUp', 'CTaskComplexEvasiveDiveAndGetUp',
              'CTaskComplexDiveFromAttachedEntityAndGetUp', 'CTaskComplexEnterAnyCarAsDriver',
              'CTaskComplexEnterCarAsDriverTimed', 'CTaskComplexEnterCarAsPassengerWait',
              'CTaskComplexFleeAnyMeans', 'CTaskComplexFleeEntity', 'CTaskComplexFleePoint',
              'CTaskComplexFleeShooting', 'CTaskComplexFollowPointRoute', 'CTaskComplexGangLeader',
              'CTaskComplexGetOnBoatSeat', 'CTaskComplexGoToPointAiming', 'CTaskComplexGoToPointShooting',
              'CTaskComplexInWater', 'CTaskComplexInvestigateDisturbance', 'CTaskComplexKillPedFromBoat',
              'CTaskComplexKillPedGroupOnFoot', 'CTaskComplexKillPedOnFoot', 'CTaskComplexKillPedOnFootStealth',
              'CTaskComplexLeaveBoat', 'CTaskComplexLeaveCarAndWander', 'CTaskComplexLeaveCarAsPassengerWait',
              'CTaskComplexOnFire', 'CTaskComplexOpenDriverDoor', 'CTaskComplexOpenPassengerDoor',
              'CTaskComplexReactToGunAimedAt', 'CTaskComplexScreamInCarThenLeave',
              'CTaskComplexSeekCoverUntilTargetDead', 'CTaskComplexSeekEntityAiming',
              'CTaskComplexSeekEntityAnyMeansXYOffset', 'CTaskComplexShuffleSeats', 'CTaskComplexSignalAtPed',
              'CTaskComplexSmartFleePoint', 'CTaskComplexUseClosestFreeScriptedAttractor', 'CTaskComplexUseEffect',
              'CTaskComplexUsePairedAttractor', 'CTaskComplexUseScriptedAttractor', 'CTaskComplexUseScriptedBrain',
              'CTaskComplexWaitForBackup', 'CTaskComplexWanderCriminal', 'CTaskComplexWanderFlee',
              'CTaskComplexWanderMedic', 'CTaskInteriorBeInHouse', 'CTaskInteriorBeInOffice',
              'CTaskInteriorBeInShop', 'CTaskInteriorGoToInfo', 'CTaskInteriorLieInBed', 'CTaskInteriorShopKeeper',
              'CTaskInteriorSitAtDesk', 'CTaskSimpleAffectSecondaryBehaviour', 'CTaskSimpleBikeJacked',
              'CTaskSimpleCarAlign', 'CTaskSimpleCarCloseDoorFromInside', 'CTaskSimpleCarCloseDoorFromOutside',
              'CTaskSimpleCarFallOut', 'CTaskSimpleCarGetOut', 'CTaskSimpleCarJumpOut',
              'CTaskSimpleCarOpenDoorFromOutside', 'CTaskSimpleCarSetPedSlowDraggedOut', 'CTaskSimpleCarShuffle',
              'CTaskSimpleCarSlowBeDraggedOut', 'CTaskSimpleDrown', 'CTaskSimpleDrownInCar',
              'CTaskSimpleDuckToggle', 'CTaskSimpleKillPedWithCar', 'CTaskSimpleNone', 'CTaskSimpleLeaveGroup',
              'CTaskSimplePickUpBike', 'CTaskSimplePlayerOnFire', 'CTaskSimpleRunAnim', 'CTaskSimpleScratchHead',
              'CTaskSimpleWaitForBus', 'CTaskSimpleWaitUntilAreaCodesMatch',
              'CTaskSimpleWaitUntilLeaderAreaCodesMatch',
              'CAcquaintance', 'CDecisionSimple', 'CEntitySeekPosCalculatorStandard',
              'CEntitySeekPosCalculatorXYOffset', 'CInformGroupEvent', 'CPedGroupIntelligence',
              'CPedScanner', 'CPedScriptedTaskRecordData', 'CPedStuckChecker', 'CPedTaskPair',
              'CPlayerRelationshipRecorder', 'CTaskComplexAttractorPartnerWait', 'CTaskComplexDestroyCar',
              'CTaskComplexDragPedFromCar', 'CTaskComplexJump', 'CTaskComplexKillPedOnFootArmed',
              'CTaskComplexLeaveAnyCar', 'CTaskComplexPartnerGreet', 'CTaskComplexPartnerShove',
              'CTaskComplexPlayHandSignalAnim', 'CTaskComplexPolicePursuit', 'CTaskComplexProstituteSolicit',
              'CTaskComplexSeekEntity<CEntitySeekPosCalculatorXYOffset>', 'CTaskComplexSeekEntity<>',
              'CTaskComplexSeekEntityStandard', 'CTaskComplexStuckInAir', 'CTaskComplexWalkRoundBuildingAttempt',
              'CTaskSimpleJump', 'CTaskSimplePause', 'CTaskSimpleSlideToCoord', 'CTaskUtilityLineUpPedWithCar',
              'CVehiclePotentialCollisionScanner', 'CVehicleScanner',
                 'CEntitySeekPosCalculatorFixedPos', 'CPedATMAttractor', 'CPedLookAtAttractor', 'CPedParkAttractor',
                 'CPedPizzaAttractor', 'CPedScriptedAttractor', 'CPedSeatAttractor', 'CPedStepAttractor',
                 'CPedStopAttractor', 'CPedTriggerScriptAttractor', 'CTaskComplexBeStill',
                 'CTaskComplexCarDriveMissionFleeScene', 'CTaskComplexCarDriveMissionKillPed', 'CTaskComplexClimb',
                 'CTaskComplexCrossRoadLookAndAchieveHeading', 'CTaskComplexDrivePointRoute',
                 'CTaskComplexEnterBoatAsDriver', 'CTaskComplexEnterCarAsPassengerTimed',
                 'CTaskComplexExtinguishFires', 'CTaskComplexFollowLeaderAnyMeans',
                 'CTaskComplexGoToPointAndStandStillAndAchieveHeading', 'CTaskComplexHitByGunResponse',
                 'CTaskComplexHitResponse', 'CTaskComplexInvestigateDeadPed', 'CTaskComplexKillCriminal',
                 'CTaskComplexKillPedOnFootMelee', 'CTaskComplexLeaveCarAndDie', 'CTaskComplexLeaveCarAndFlee',
                 'CTaskComplexMoveBackAndJump', 'CTaskComplexPassObject', 'CTaskComplexRoadRage',
                 'CTaskComplexSitDownThenIdleThenStandUp', 'CTaskComplexStareAtPed', 'CTaskComplexStealCar',
                 'CTaskComplexUseAttractor', 'CTaskComplexUseAttractorPartner',
                 'CTaskComplexUseClosestFreeScriptedAttractorRun',
                 'CTaskComplexUseClosestFreeScriptedAttractorSprint', 'CTaskComplexUseEffectRunning',
                 'CTaskComplexUseEffectSprinting', 'CTaskComplexUseGoggles', 'CTaskComplexWaitAtAttractor',
                 'CTaskComplexWaitForBus', 'CTaskComplexWaitForDryWeather', 'CTaskComplexWalkAlongsidePed',
                 'CTaskComplexWanderProstitute', 'CTaskInteriorUseInfo',
                 'CTaskSimpleCarGoToPointNearDoorUntilDoorNotInUse', 'CTaskSimpleCarOpenLockedDoorFromOutside',
                 'CTaskSimpleCarSetTempAction', 'CTaskSimpleCarWaitForDoorNotToBeInUse', 'CTaskSimpleChat',
                 'CTaskSimpleClearLookAt', 'CTaskSimpleCower', 'CTaskSimpleDoHandSignal', 'CTaskSimpleFinishBrain',
                 'CTaskSimpleGunControl', 'CTaskSimpleHandsUp', 'CTaskSimpleHitByGunFromFront',
                 'CTaskSimpleHitByGunFromLeft', 'CTaskSimpleHitByGunFromRear', 'CTaskSimpleHitByGunFromRight',
                 'CTaskSimpleHitFromBack', 'CTaskSimpleHitFromBehind', 'CTaskSimpleHitFromFront',
                 'CTaskSimpleHitFromLeft', 'CTaskSimpleHitFromRight', 'CTaskSimpleHitWall', 'CTaskSimpleLookAbout',
                 'CTaskSimpleRunTimedAnim', 'CTaskSimpleSay', 'CTaskSimpleSetCharDecisionMaker',
                 'CTaskSimpleSetCharIgnoreWeaponRangeFlag', 'CTaskSimpleSetKindaStayInSamePlace',
                 'CTaskSimpleSetPedAsAutoDriver', 'CTaskSimpleShakeFist', 'CTaskSimpleSitDown', 'CTaskSimpleSitIdle',
                 'CTaskSimpleStandUp', 'CTaskSimpleTurn180', 'CTaskSimpleUseAtm', 'CTaskSimpleWaitUntilPedIsInCar',
                 'CTaskComplexFollowPatrolRoute', 'CTaskInteriorSitInChair', 'CTaskSimpleRunAnimLoopedMiddle'],
    'sa-veh': ['tTransmissionGear', 'cTransmission', 'tHandlingData', 'tBikeHandlingData',
               'tBoatHandlingData', 'tFlyingHandlingData', 'CDoor', 'CBouncingPanel', 'CDamageManager', 'CAutomobile',
               'CHeli', 'CPlane', 'CMonsterTruck', 'CQuadBike', 'CTrailer', 'CRideAnimData', 'CBike', 'CBmx', 'CBoat', 'CTrain'],
    'sa-audio': ['tBeatInfo', 'tTrackInfo::tBeat', 'tTrackInfo', 'tRadioSettings', 'tRadioState', 'tUserTracksInfo',
                 'tVehicleAudioSettings', 'CAEAudioHardwarePlayFlags', 'CAEBankSlotItem', 'CAEBankSlot',
                 'CAEBankLoader', 'CAEMP3BankLoader', 'CAESoundRequest', 'CAEDataStream', 'CAEStreamingDecoder',
                 'CAEMFDecoder', 'CAEVorbisDecoder', 'CAEWaveDecoder', 'CAEWMADecoder', 'CAEAudioChannel',
                 'CAEStaticChannel', 'CAEStreamingChannel', 'CAETrackLoader', 'CAEStreamThread',
                 'CAESmoothFadeThread', 'CAEAudioHardware', 'CAESoundManager', 'CAEPedSpeechSlot',
                 'CAETwinLoopSoundEntity', 'CAEFrontendAudioEntity', 'CAEScriptAudioEntity',
                 'CAECollisionAudioEntity', 'CAEGlobalWeaponAudioEntity', 'CAEPedlessSpeechAudioEntity',
                 'CAEDoorAudioEntity', 'CAEWeaponAudioEntity', 'CAEPedWeaponAudioEntity', 'CAEPedAudioEntity',
                 'CAEPedSpeechAudioEntity', 'CAEVehicleAudioEntity::tEngineSound', 'CAEVehicleAudioEntity',
                 'CAEExplosionAudioEntity', 'CAEFireAudioEntity', 'CAEWaterCannonAudioEntity',
                 'CAEWeatherAudioEntity', 'CAERadioTrackManager', 'CAEUserRadioTrackManager',
                 'CAEAmbienceTrackManager::tAmbienceSettings', 'CAEAmbienceTrackManager', 'CAECutsceneTrackManager',
                 'CAudioEngine'],
    'sa-cam': ['CamTweak', 'CQueuedMode', 'CCamPathSplines', 'CHandShaker', 'CCam', 'CIdleCam', 'CCamera'],
    'sa-weapon': ['CBulletInfo', 'CShotInfo', 'CExplosion', 'CFire', 'CFireManager', 'CProjectileInfo', 'CProjectile',
                  'CWaterCannon'],
    'sa-script': ['CRunningScript', 'tMissionCleanupEntity', 'CMissionCleanup', 'tScriptResource',
                  'CScriptResourceManager', 'CStreamedScripts::CStreamedScriptInfo', 'CStreamedScripts',
                  'tScriptSearchlight', 'tScriptCheckpoint', 'tScriptSphere', 'tScriptText', 'tScriptRectangle',
                  'tScriptEffectSystem', 'tScriptSequence', 'CScriptRoadBlock', 'CScriptedBrainTaskEntry',
                  'tScriptBrainWaitEntity', 'tScriptSwitchCase', 'tMissionTextOffset',
                  'CMissionTextOffsets'],
    'sa-render': ['CRGBA', 'CQuaternion', 'CSprite2d', 'tRenderListEntry', 'CRepeatSector', 'CSector', 'CShadowCamera',
                  'CRealTimeShadow', 'CRealTimeShadowManager', 'CPolyBunch', 'CRegisteredShadow', 'CStaticShadow',
                  'CPermanentShadow', 'CStencilShadowObject', 'CRegisteredCorona', 'CPointLight', 'C3dMarker',
                  'CCheckpoint', 'CBulletTrace', 'CBird', 'CFallingGlassPane', 'COccluder', 'CActiveOccluderLine',
                  'CActiveOccluder', 'CColourSet', 'CTimeCycleBox', 'CPlantLocTri', 'CPlantColEntEntry', 'PPTriPlant',
                  'CRegisteredMotionBlurStreak', 'CPlaneTrail', 'CWeaponEffects', 'CGamma', 'CSkidmark',
                  'CustomEnvMapPipeMaterialData', 'CustomEnvMapPipeAtomicData', 'CustomSpecMapPipeMaterialData',
                  'D3DIndexDataBuffer', 'D3DTextureBuffer', 'FxInfo_c', 'FxInfoManager_c', 'FxMemoryPool_c',
                  'FxFrustumInfo_c', 'FxSphere_c', 'FxBox_c', 'FxPlane_c', 'FxPrimBP_c', 'FxPrim_c', 'FxEmitterBP_c',
                  'FxEmitter_c', 'FxEmitterPrt_c', 'FxPrtMult_c', 'FxSystemBP_c', 'FxManager_c', 'Fx_c',
                  'MovementInfo_t', 'EmissionInfo_t', 'RenderInfo_t', 'ProcSurfaceInfo_c', 'ProcObjectListItem',
                  'ProcObjectMan_c'],
}
LAYER_ORDER = ['sa-core', 'sa-rwcore', 'sa-stream', 'sa-input', 'sa-anim', 'sa-world', 'sa-pop', 'sa-ped', 'sa-veh', 'sa-ai', 'sa-render', 'sa-audio', 'sa-cam',
               'sa-weapon', 'sa-script']
# the crates of LAYER_ORDER a crate depends on, where not every crate before it (sa-ai and sa-ped are siblings)
DEPS = {'sa-ai': ['sa-core', 'sa-world', 'sa-anim'], 'sa-input': ['sa-core']}
# C++ enums the code compares with plain integers (a virtual's result, a constructor argument): a module of
# constants per enum in the owning crate's views (module, C++ enum, prefix left out, Rust type)
CONST_ENUMS = {'sa-anim': [('anim_id', 'AnimationId', 'ANIM_ID_', 'u32')],
               'sa-ai': [('task_type', 'eTaskType', 'TASK_', 'i32'), ('event_type', 'eEventType', 'EVENT_', 'i32')]}


def crate_deps(crate):
    """The workspace crates `crate` depends on (the `path = "../x"` entries of its Cargo.toml's dependency
    sections, dev-dependencies left out)."""
    text = (ROOT / 'crates' / crate / 'Cargo.toml').read_text()
    sections = re.split(r'^\[([^\]]+)\]\s*$', text, flags=re.M)
    deps = set()
    for head, body in zip(sections[1::2], sections[2::2]):
        if head.endswith('dependencies') and 'dev-dependencies' not in head:
            deps |= set(re.findall(r'path\s*=\s*"\.\./([\w-]+)"', body))
    return deps


PRIM = {'uint8': 'u8', 'unsigned char': 'u8', 'RwUInt8': 'u8', 'int8': 'i8', 'signed char': 'i8', 'char': 'i8',
        'RwInt8': 'i8', 'uint16': 'u16', 'unsigned short': 'u16', 'RwUInt16': 'u16', 'int16': 'i16', 'short': 'i16',
        'RwInt16': 'i16', 'uint32': 'u32', 'unsigned int': 'u32', 'unsigned long': 'u32', 'RwUInt32': 'u32',
        'int32': 'i32', 'int': 'i32', 'long': 'i32', 'RwInt32': 'i32', 'float': 'f32', 'RwReal': 'f32',
        'double': 'f64', '_Bool': 'bool', 'bool': 'bool', 'int64': 'i64', 'uint64': 'u64', 'RwBool': 'i32'}
INT_BY_SIZE = {1: 'u8', 2: 'u16', 4: 'i32'}
EMITTED_ENUMS = set()
# enum items whose gta-reversed spelling makes no Rust name of its own (a leading digit, run-together words)
VARIANT_NAMES = {
    ('ePickupType', 'PICKUP_2P'): 'TwoPlayer',
    ('ePickupType', 'PICKUP_FLOATINGPACKAGE'): 'FloatingPackage',
    ('ePickupType', 'PICKUP_FLOATINGPACKAGE_FLOATING'): 'FloatingPackageFloating',
    ('ePickupType', 'PICKUP_PROPERTY_FORSALE'): 'PropertyForSale',
    ('ePickupType', 'PICKUP_MONEY_DOESNTDISAPPEAR'): 'MoneyDoesntDisappear',
    ('ePickupType', 'PICKUP_COLLECTABLE1'): 'Collectable',
    ('eObjectType', 'OBJECT_UNKNOWN'): 'Unclassified',
    ('eGarageDoorState', 'GARAGE_DOOR_WAITING_PLAYER_TO_EXIT'): 'WaitingForPlayerToExit',
    ('eObjectType', 'OBJECT_TYPE_CUTSCENE'): 'Cutscene',
    ('eObjectType', 'OBJECT_TYPE_DECORATION'): 'Decoration',
}
RESERVED = {'ptr', 'field', 'is_null', 'from_ptr', 'at'}
HEADER = """//! Generated by `tools/gen/views_rs.py` from `catalog/fields.csv` and `catalog/field-names.csv`: the typed
//! views of the game's classes this crate holds (ADR-006). Do not edit by hand.
#![allow(dead_code, unused_imports, clippy::all)]
"""


def load():
    rows = list(csv.DictReader(open(FIELDS, newline='')))
    by_class = {}
    for r in rows:
        by_class.setdefault(r['class'], []).append(r)
    if EXTRA.exists():
        with open(EXTRA, newline='') as f:
            for r in csv.DictReader(x for x in f if not x.startswith('#')):
                if r['class'] in by_class and not r['field']:
                    sys.exit(f'views_rs: {r["class"]} of {EXTRA.name} is also in {FIELDS.name}')
                by_class.setdefault(r['class'], []).append(r)
    over = {}
    if NAMES.exists():
        with open(NAMES, newline='') as f:
            for r in csv.DictReader(x for x in f if not x.startswith('#')):
                over[(r['class'], r['field'])] = r
    return by_class, over


def camel(s):
    return ''.join(w[:1].upper() + w[1:].lower() for w in re.split(r'[_\W]+', s) if w)


def rust_class(by_class, over, c):
    o = over.get((c, ''))
    if o and o['rust']:
        return o['rust']
    head = by_class[c][0]
    if head['rust']:
        return head['rust']
    last = c.split('::')[-1]
    return re.sub(r'^[Ct](?=[A-Z])', '', last)


def strip_kw(t):
    return re.sub(r'\b(?:class|struct|union|enum)\s+', '', t).strip()


def int_of(t, size):
    return PRIM.get(t) or INT_BY_SIZE.get(size, 'u32')


# ---- enums ------------------------------------------------------------------------------------------------------
ENUM_NAMES = set()


def is_cpp_enum(name):
    """Whether gta-reversed's headers declare an enum `name`."""
    if not ENUM_NAMES:
        for p in sorted(GR.rglob('*.h')):
            ENUM_NAMES.update(re.findall(r'\benum\s+(?:class\s+|struct\s+)?(\w+)\b\s*(?::\s*[\w:]+\s*)?\{',
                                         p.read_text(errors='replace')))
    return name in ENUM_NAMES


def cpp_enum(name):
    """[(variant, value)] of the C++ enum `name` in gta-reversed's headers."""
    pat = re.compile(r'\benum\s+(?:class\s+)?' + re.escape(name) + r'\b[^;{]*\{(.*?)\}', re.S)
    for p in sorted(GR.rglob('*.h')):
        m = pat.search(p.read_text(errors='replace'))
        if not m:
            continue
        body = re.sub(r'//[^\n]*|/\*.*?\*/', '', m.group(1), flags=re.S)
        out, nxt = [], 0
        for item in body.split(','):
            item = item.strip()
            if not item:
                continue
            k, _, v = item.partition('=')
            k, v = k.strip(), v.strip()
            if v:
                sh = re.fullmatch(r'(\w+)\s*<<\s*(\w+)', v)
                nxt = int(sh.group(1), 0) << int(sh.group(2), 0) if sh else int(v, 0)
            out.append((k, nxt))
            nxt += 1
        return out
    sys.exit(f'views_rs: enum {name} not found in gta-reversed')


def enum_code(rust, cpp, raw):
    name_of_enum = cpp
    items = cpp_enum(cpp)
    keys = [k for k, _ in items]
    prefix = ''
    if len(keys) > 1:
        common = keys[0]
        for k in keys[1:]:
            while not k.startswith(common):
                common = common[:-1]
        prefix = common[:common.rfind('_') + 1] if '_' in common else ''
    variants = [(VARIANT_NAMES.get((name_of_enum, k)) or camel(k[len(prefix):]), v) for k, v in items]
    lines = ['#[derive(Clone, Copy, PartialEq, Eq, Debug)]', f'pub enum {rust} {{']
    lines += [f'    {n},' for n, _ in variants]
    lines += [f'    Unknown({raw}),', '}', '']
    lines += [f'impl Value for {rust} {{', f'    type Raw = {raw};', '    #[inline(always)]',
              f'    fn from_raw(raw: {raw}) -> Self {{', '        match raw {']
    lines += [f'            {v} => Self::{n},' for n, v in variants]
    lines += ['            n => Self::Unknown(n),', '        }', '    }', '    #[inline(always)]',
              f'    fn into_raw(self) -> {raw} {{', '        match self {']
    lines += [f'            Self::{n} => {v},' for n, v in variants]
    lines += ['            Self::Unknown(n) => n,', '        }', '    }', '}', '']
    return lines


def enum_flags_code(rust, cpp, raw):
    """A `bitflags` type from a C++ enum of single-bit masks (the zero member left out), or, for `#NAME=bit,...`,
    from the listed bits (a word gta-reversed leaves unnamed; the names carry the evidence's meaning)."""
    if cpp.startswith('#'):
        items = [(k, 1 << int(v)) for k, v in (i.split('=') for i in cpp[1:].split(','))]
    else:
        items = [(k, v) for k, v in cpp_enum(cpp) if v]
    if cpp.startswith('#'):
        lines = ['bitflags! {', '    #[derive(Clone, Copy, PartialEq, Eq, Debug)]', f'    pub struct {rust}: {raw} {{']
        lines += [f'        const {k} = 1 << {v.bit_length() - 1};' for k, v in items]
        return lines + ['    }', '}', f'sa_core::flags_value!({rust});', '']
    keys = [k for k, _ in items]
    common = keys[0]
    for k in keys[1:]:
        while not k.startswith(common):
            common = common[:-1]
    prefix = common[:common.rfind('_') + 1] if '_' in common else ''
    lines = ['bitflags! {', '    #[derive(Clone, Copy, PartialEq, Eq, Debug)]', f'    pub struct {rust}: {raw} {{']
    for k, v in items:
        n = k[len(prefix):].upper()
        if not n[:1].isalpha():
            n = f'BIT_{v.bit_length() - 1}'
        lines.append(f'        const {n} = 1 << {v.bit_length() - 1};')
    lines += ['    }', '}', f'sa_core::flags_value!({rust});', '']
    return lines


# ---- one class --------------------------------------------------------------------------------------------------
def gen_class(c, by_class, over, visible, notes, crate_of=None, visible_at=None):
    rows = by_class[c][1:]
    head = by_class[c][0]
    name = visible[c]
    base = head['base']
    out, extra, accessors = [], [], []
    base_part = ''
    if base:
        if base in visible:
            base_part = f': {visible[base]}'
        else:
            notes.append(f'{c}: base {base} has no view here, no Deref')
    out.append(f'sa_core::view!(pub struct {name}{base_part}, size {int(head["size"]):#x});')
    ancestors = []
    b = by_class.get(base, [{}])[0].get('base') if base else ''
    while b and b in visible:
        ancestors.append(visible[b])
        b = by_class[b][0]['base']
    if ancestors:
        out.append(f'sa_core::view_upcasts!({name} => {", ".join(ancestors)});')
    out.append('')

    plain = [r for r in rows if not r['bits']]
    bits = [r for r in rows if r['bits']]

    # flag storages: a union scalar covering the bits, else the aligned dword of byte-wide bool bits, else the unit
    def size_of(r):
        return int(r['size']) if r['size'] else 4

    bit_bytes = {int(r['offset'], 16) for r in bits if strip_kw(r['type']) in ('_Bool', 'bool')}

    field_bytes = {int(r['offset'], 16) + i for r in rows if r['offset'] and r['field'] for i in range(size_of(r))}

    def bool_word(word):
        # a block of bool bytes, its last bytes possibly padding (CPed's fourth flag dword holds three)
        held = [word + i in bit_bytes for i in range(4)]
        pad = [word + i not in field_bytes for i in range(4)]
        return word + 4 <= int(head['size']) and held[0] and all(h or p for h, p in zip(held, pad)) and \
            held == sorted(held, reverse=True)

    storages = {}  # offset -> {'row', 'size', 'flags': [(bit, name)], 'multi': [(lo, width, row)]}
    for r in bits:
        off = int(r['offset'], 16)
        lo, hi = map(int, r['bits'].split('-'))
        s = size_of(r)
        unit = off & ~(s - 1)
        absbit = (off - unit) * 8 + lo
        cover = None
        for p in plain:
            po, ps = int(p['offset'], 16), size_of(p)
            if strip_kw(p['type']) in PRIM and po <= unit and unit + s <= po + ps and ps in (1, 2, 4):
                if cover is None or ps > size_of(cover):
                    cover = p
        if cover is not None:
            st, ss, row = int(cover['offset'], 16), size_of(cover), cover
        elif s == 1 and bool_word(off & ~3):
            # bool bitfields are byte units; the original reads the four bytes of a flag block as one dword
            st, ss, row = off & ~3, 4, None
        else:
            st, ss, row = unit, s, None
        b = (off - st) * 8 + lo
        g = storages.setdefault(st, {'row': row, 'size': ss, 'flags': [], 'multi': []})
        if hi == lo:
            g['flags'].append((b, r['rust'], r))
        else:
            g['multi'].append((b, hi - lo + 1, r))
    storage_rows = {id(g['row']) for g in storages.values() if g['row'] is not None}

    flag_types = {}
    for st, g in sorted(storages.items()):
        key = g['row']['field'] if g['row'] is not None else f'@{st:#x}'
        o = over.get((c, key), {})
        acc = o.get('rust') or (g['row']['rust'] if g['row'] is not None else f'flags_{st:x}')
        if not g['flags']:
            g['acc'] = acc
            continue
        tname = o.get('value') or (f'{name}Flags' if len([x for x in storages.values() if x['flags']]) == 1
                                    else f'{name}{camel(acc)}')
        raw = {1: 'u8', 2: 'u16', 4: 'u32'}[g['size']]
        flag_types[st] = tname
        g['acc'] = acc
        consts = []
        seen = set()
        for b, fname, r in sorted(g['flags']):
            fo = over.get((c, r['field']), {})
            fname = fo.get('rust') or fname
            if fname in seen:
                fname = f'{fname}_{b}'
            seen.add(fname)
            consts.append((fname, b))
        # the same flag word already generated in a crate this one depends on: use that type
        prev = FLAG_TYPES.get(tname)
        if prev is not None:
            if prev[0] not in CUR['lower'] or prev[1:] != (raw, tuple(consts)):
                sys.exit(f'views_rs: flag type {tname} of {c} differs from the one in {prev[0]}')
            CUR['imports'].setdefault(prev[0], set()).add(tname)
            continue
        FLAG_TYPES[tname] = (CUR['crate'], raw, tuple(consts))
        extra.append('bitflags! {')
        extra.append('    #[derive(Clone, Copy, PartialEq, Eq, Debug)]')
        extra.append(f'    pub struct {tname}: {raw} {{')
        for fname, b in consts:
            extra.append(f'        const {fname} = 1 << {b};')
        extra.append('    }')
        extra.append('}')
        extra.append(f'sa_core::flags_value!({tname});')
        extra.append('')

    used = set()

    def emit(acc, ty, off):
        if acc in RESERVED:
            acc += '_'
        if acc in used:
            notes.append(f'{c}: two fields named {acc}; the one at {off:#x} is {acc}_{off:x}')
            acc = f'{acc}_{off:x}'
        used.add(acc)
        ACCESSORS.setdefault(c, {})[acc] = off
        accessors.append(f'    #[inline(always)]\n    pub fn {acc}(self) -> {ty} {{\n        self.field({off:#x})\n    }}')

    def place(t, size, r):
        """The place type of one field (or array element) of C++ type `t`."""
        t = re.sub(r',\s+', ',', strip_kw(t))
        m = re.match(r'^FixedFloat<([^,]+),[^>]*>$', t)
        if m and m.group(1) in PRIM:
            # the stored integer: the ports apply the scale where the original does
            return f'Field<{PRIM[m.group(1)]}>'
        m = re.match(r'^std::array<(.*),\s*(\d+)>$', t)
        if m:
            el = m.group(1).strip()
            n = int(m.group(2))
            esz = size // n if size else None
            return f'Array<{place(el, esz, r)}, {n}>'
        m = re.match(r'^(.*)\[(\d+)\]$', t)
        if m:
            el, n = m.group(1).strip(), int(m.group(2))
            if el in ('char', 'unsigned char', 'uint8', 'RwChar'):
                return f'Field<[u8; {n}]>'
            esz = size // n if size else None
            return f'Array<{place(el, esz, r)}, {n}>'
        m = re.match(r'^notsa::EntityRef<(.*)>$', t)
        if m:
            # a pointer that keeps its entity's reference registered
            t = (m.group(1).strip() or 'CEntity') + ' *'
        if t.endswith('*') and over.get((c, r['field']), {}).get('kind') != 'type':
            pointee = strip_kw(t[:-1].strip())
            if pointee in visible and not pointee.endswith('*'):
                return f'Field<Option<{visible[pointee]}>>'
            return 'Field<GPtr<u8>>'
        o = over.get((c, r['field']), {})
        if o.get('kind') == 'enum':
            return f'Field<{o["value"].split(":")[0]}>'
        if o.get('kind') == 'type':
            return f'Field<{o["value"]}>'
        if t in PRIM:
            return f'Field<{PRIM[t]}>'
        if t not in visible and t.replace(' ', '') in visible:
            # fields.csv spells a template argument `signed char` as `signedchar` in the class's own name
            t = t.replace(' ', '')
        if t in visible:
            return visible[t]
        if size in INT_BY_SIZE and not re.search(r'[A-Z]\w*Vector|CQuaternion|Matrix', t) and \
                (t.startswith('e') or t.startswith('notsa::WEnum') or t in ('DWORD', 'WORD', 'BYTE') or is_cpp_enum(t)):
            return f'Field<{INT_BY_SIZE[size]}>'
        return f'Field<[u8; {size}]>' if size else 'Field<[u8; 0]>'

    for r in plain:
        if r['type'] == 'struct (unnamed)':
            continue
        off = int(r['offset'], 16)
        o = over.get((c, r['field']), {})
        acc = o.get('rust') or r['rust']
        if id(r) in storage_rows and off in flag_types:
            emit(acc, f'Field<{flag_types[off]}>', off)
            continue
        if r['field'] == 'vtable':
            emit('vtable', 'Field<u32>', off)
            continue
        if o.get('kind') == 'flags' and ':' in o['value']:
            rust_flags, cpp = o['value'].split(':')
            if rust_flags not in EMITTED_ENUMS:
                EMITTED_ENUMS.add(rust_flags)
                extra += enum_flags_code(rust_flags, cpp, {1: 'u8', 2: 'u16', 4: 'u32'}[int(r['size'])])
            emit(acc, f'Field<{rust_flags}>', off)
            continue
        if o.get('kind') == 'enum':
            rust_enum, cpp = o['value'].split(':')
            raw = INT_BY_SIZE[int(r['size'])]
            if rust_enum not in EMITTED_ENUMS:
                EMITTED_ENUMS.add(rust_enum)
                extra += enum_code(rust_enum, cpp, raw)
        emit(acc, place(r['type'], int(r['size']) if r['size'] else None, r), off)
    for st, g in sorted(storages.items()):
        if g['row'] is None and g['flags']:
            emit(g['acc'], f'Field<{flag_types[st]}>', st)
        raw = {1: 'u8', 2: 'u16', 4: 'u32'}[g['size']]
        for lo, width, r in sorted(g['multi'], key=lambda x: x[0]):
            o = over.get((c, r['field']), {})
            emit(o.get('rust') or r['rust'].lower(), f'Bits<{raw}, {lo}, {width}>', st)

    # pointers of base classes in lower crates to classes visible only here: typed on this view
    b = base
    while crate_of and b and b in crate_of and crate_of[b] != crate_of[c]:
        seen_there = visible_at[crate_of[b]]
        for r in by_class[b][1:]:
            if r['bits'] or not r['type'].endswith('*'):
                continue
            pointee = strip_kw(r['type'][:-1].strip())
            if pointee in visible and pointee not in seen_there and not pointee.endswith('*'):
                o = over.get((b, r['field']), {})
                emit(o.get('rust') or r['rust'], f'Field<Option<{visible[pointee]}>>', int(r['offset'], 16))
        b = by_class[b][0]['base']

    out.append(f'impl {name} {{')
    out.append('\n\n'.join(accessors))
    out.append('}')
    out.append('')
    return extra + out


FLAG_TYPES = {}
# class -> {accessor: offset}, to report a derived field that hides a base's accessor of the same name
ACCESSORS = {}
CUR = {}


def generate():
    by_class, over = load()
    files, notes, all_names = {}, [], []
    names_of, visible_at, crate_of = {}, {}, {}
    for crate in LAYER_ORDER:
        for c in CRATES[crate]:
            crate_of[c] = crate
            if c not in by_class:
                sys.exit(f'views_rs: {c} is not in catalog/fields.csv')
            names_of[c] = rust_class(by_class, over, c)
        body = [HEADER, 'use sa_core::mem::GPtr;', 'use sa_core::view::bitflags::bitflags;',
                'use sa_core::view::{Array, Bits, Field, Value, View};']
        # only the crates this one depends on: siblings (sa-ped, sa-veh) do not see each other's views
        deps = crate_deps(crate)
        lower = DEPS.get(crate) or [x for x in LAYER_ORDER[:LAYER_ORDER.index(crate)] if x in deps]
        visible = {c: n for c, n in names_of.items() if crate_of[c] in lower or crate_of[c] == crate}
        CUR.update(crate=crate, lower=lower, imports={})
        at = len(body)
        body.append('')
        visible = {c: names_of[c] for lc in lower + [crate] for c in CRATES[lc]}
        visible_at[crate] = set(visible)
        for c in CRATES[crate]:
            body += gen_class(c, by_class, over, visible, notes, crate_of, visible_at)
            all_names.append(visible[c])
        uses = []
        for lc in lower:
            names = sorted({visible[c] for c in CRATES[lc]} | CUR['imports'].get(lc, set()))
            uses.append(f'use {lc.replace("-", "_")}::views::{{{", ".join(names)}}};')
        body[at:at] = uses
        for mod, cpp, prefix, ty in CONST_ENUMS.get(crate, []):
            body.append(f'pub mod {mod} {{')
            for k, v in cpp_enum(cpp):
                n = k[len(prefix):] if k.startswith(prefix) else k
                if ty.startswith('u') and v < 0:
                    v = f'{v & 0xFFFFFFFF:#X}'.replace('0X', '0x')
                body.append(f'    pub const {n}: {ty} = {v};')
            body += ['}', '']
        files[ROOT / 'crates' / crate / 'src' / 'views.rs'] = '\n'.join(body).rstrip() + '\n'
    macro = ['//! Generated by `tools/gen/views_rs.py`: the names of the typed views (ADR-006), which `#[hook]` counts',
             '//! as one i686 stack word each, like the pointers they are. Do not edit by hand.', '',
             'pub const VIEW_TYPES: &[&str] = &[']
    macro += [f'    "{n}",' for n in sorted(all_names)]
    macro += ['];', '']
    files[ROOT / 'crates' / 'sa-macros' / 'src' / 'view_types.rs'] = '\n'.join(macro)
    return files, notes


def main():
    check = '--check' in sys.argv
    files, notes = generate()
    bad = 0
    for p, text in files.items():
        if check:
            if not p.exists() or p.read_text() != text:
                print(f'differs: {p.relative_to(ROOT)} (run tools/gen/views_rs.py)')
                bad += 1
        else:
            p.write_text(text)
    for n in notes:
        print('note:', n)
    by_class, _ = load()
    for c, accs in sorted(ACCESSORS.items()):
        b = by_class[c][0]['base']
        while b:
            for acc, off in sorted(ACCESSORS.get(b, {}).items()):
                if acc in accs and accs[acc] != off:
                    print(f'shadow: {c}::{acc} (+{accs[acc]:#x}) hides {b}::{acc} (+{off:#x}); '
                          f'name the base one through its view ({b} view)')
            b = by_class[b][0]['base'] if b in by_class else ''
    print(f'views_rs: {sum(len(v) for v in CRATES.values())} views in {len(CRATES)} crates'
          f'{"; " + str(bad) + " files differ" if bad else ""}')
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
