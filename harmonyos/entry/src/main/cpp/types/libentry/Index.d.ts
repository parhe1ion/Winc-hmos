/*
 * Copyright (c) 2026 Huawei Device Co., Ltd.
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * Winc-hmos 于 2026-12-29 修改此文件，声明编辑器窗口和事件接口。
 */

export const resize: (id: bigint, width: number, height: number, density: number) => void;
export const detach: () => void;
export const redraw: () => void;
export const dispatch: (event: string) => string;
